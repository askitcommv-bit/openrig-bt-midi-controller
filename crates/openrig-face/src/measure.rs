//! Raw measurements from face points. Each is a ratio or an angle between points of the same
//! face, so moving nearer to or further from the camera doesn't change it.

/// The points the measurements need, in pixels of an upright camera picture (x right, y down).
/// Pixels, not fractions of the picture: a wide picture's fractions would bend the angles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Points {
    pub upper_lip: [f32; 2],
    pub lower_lip: [f32; 2],
    /// Outer corners of the eyes, left and right in the picture.
    pub left_eye: [f32; 2],
    pub right_eye: [f32; 2],
    /// Between the eyebrows, and under the nose: rigid points, so opening the mouth doesn't
    /// change their distance (the chin's would).
    pub brow_centre: [f32; 2],
    pub nose_base: [f32; 2],
}

impl Points {
    /// Where the points sit in MediaPipe's face mesh, in the order of the fields.
    pub const MESH: [usize; 6] = [13, 14, 33, 263, 9, 2];

    /// Picks the points out of a whole mesh of (x, y) fractions of a `width` x `height` picture.
    pub fn from_mesh(mesh: &[[f32; 2]], width: f32, height: f32) -> Option<Self> {
        let mut p = [[0.0; 2]; 6];
        for (out, i) in p.iter_mut().zip(Self::MESH) {
            let [x, y] = *mesh.get(i)?;
            if !(x.is_finite() && y.is_finite()) {
                return None;
            }
            *out = [x * width, y * height];
        }
        let [upper_lip, lower_lip, left_eye, right_eye, brow_centre, nose_base] = p;
        Some(Self { upper_lip, lower_lip, left_eye, right_eye, brow_centre, nose_base })
    }

    /// The same face with the picture turned clockwise by `degrees`.
    pub fn turned(&self, degrees: f32) -> Self {
        let (s, c) = degrees.to_radians().sin_cos();
        let t = |[x, y]: [f32; 2]| [x * c - y * s, x * s + y * c];
        Self {
            upper_lip: t(self.upper_lip),
            lower_lip: t(self.lower_lip),
            left_eye: t(self.left_eye),
            right_eye: t(self.right_eye),
            brow_centre: t(self.brow_centre),
            nose_base: t(self.nose_base),
        }
    }
}

/// A movement a control can follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(rename_all = "snake_case"))]
pub enum Source {
    #[default]
    Mouth,
    HeadTilt,
}

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

impl Source {
    /// Mouth: the gap between the lips over the brow-to-nose length (0 closed, about 1 wide open).
    /// Head tilt: degrees, positive towards the right of the picture. `None` when the points are
    /// too close together to mean anything.
    pub fn measure(self, p: &Points) -> Option<f32> {
        match self {
            Source::Mouth => {
                let scale = distance(p.brow_centre, p.nose_base);
                (scale >= 4.0).then(|| distance(p.upper_lip, p.lower_lip) / scale)
            }
            Source::HeadTilt => {
                let (dx, dy) = (p.right_eye[0] - p.left_eye[0], p.right_eye[1] - p.left_eye[1]);
                (dx.hypot(dy) >= 4.0).then(|| dy.atan2(dx).to_degrees())
            }
        }
    }

    /// The least a player's range may span, so noise never becomes full travel.
    pub fn min_span(self) -> f32 {
        match self {
            Source::Mouth => 0.12,
            Source::HeadTilt => 6.0,
        }
    }

    /// The measurements a meter should show, from end to end: a bit past what a face can do.
    pub fn reach(self) -> [f32; 2] {
        match self {
            Source::Mouth => [0.0, 1.0],
            Source::HeadTilt => [-45.0, 45.0],
        }
    }

    /// Whether the rest position is the middle of the travel (tilt goes both ways).
    pub fn centred(self) -> bool {
        self == Source::HeadTilt
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A face `size` pixels from brow to nose, mouth open by `mouth`, turned by `tilt` degrees.
    pub(crate) fn face(size: f32, mouth: f32, tilt: f32) -> Points {
        let (s, c) = tilt.to_radians().sin_cos();
        let at = |x: f32, y: f32| [320.0 + size * (x * c - y * s), 240.0 + size * (x * s + y * c)];
        Points {
            upper_lip: at(0.0, 0.7),
            lower_lip: at(0.0, 0.7 + mouth),
            left_eye: at(-0.9, -0.2),
            right_eye: at(0.9, -0.2),
            brow_centre: at(0.0, -0.5),
            nose_base: at(0.0, 0.5),
        }
    }

    #[test]
    fn distance_to_the_camera_changes_nothing() {
        for size in [30.0, 60.0, 150.0] {
            assert!((Source::Mouth.measure(&face(size, 0.4, 0.0)).unwrap() - 0.4).abs() < 1e-3);
            assert!((Source::HeadTilt.measure(&face(size, 0.4, 17.0)).unwrap() - 17.0).abs() < 1e-2);
        }
    }

    #[test]
    fn mouth_and_tilt_do_not_move_each_other() {
        assert!((Source::Mouth.measure(&face(60.0, 0.4, 25.0)).unwrap() - 0.4).abs() < 1e-3);
        assert!((Source::HeadTilt.measure(&face(60.0, 0.9, -12.0)).unwrap() + 12.0).abs() < 1e-2);
    }

    #[test]
    fn a_wide_picture_does_not_bend_the_angle() {
        let p = face(60.0, 0.2, 20.0);
        let mut mesh = vec![[0.0; 2]; 478];
        let all = [p.upper_lip, p.lower_lip, p.left_eye, p.right_eye, p.brow_centre, p.nose_base];
        for (i, q) in Points::MESH.into_iter().zip(all) {
            mesh[i] = [q[0] / 640.0, q[1] / 360.0];
        }
        let back = Points::from_mesh(&mesh, 640.0, 360.0).unwrap();
        assert!((Source::HeadTilt.measure(&back).unwrap() - 20.0).abs() < 1e-2);
    }

    #[test]
    fn unusable_points_give_nothing() {
        assert_eq!(Source::Mouth.measure(&face(1.0, 0.4, 0.0)), None);
        assert_eq!(Points::from_mesh(&[[0.5; 2]; 10], 640.0, 480.0), None);
        assert_eq!(Points::from_mesh(&vec![[f32::NAN; 2]; 478], 640.0, 480.0), None);
    }
}
