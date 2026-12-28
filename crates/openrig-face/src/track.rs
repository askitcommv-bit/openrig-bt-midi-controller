//! Finding a face and its 478 points, picture after picture, on the device.
//!
//! The way MediaPipe's Face Landmarker works, with its models: a small detector looks at the whole
//! picture until it finds a face; from then on the points of one picture say where to look in the
//! next, so only the points model runs. The detector returns when the face is lost.

use crate::image::{Outside, Square, Yuv};
use std::f32::consts::FRAC_PI_2;

/// The two face models. `None`: the model couldn't run.
pub trait Models {
    /// Face detector: 128 x 128 RGB (-1..1) to 896 boxes (16 numbers each) and their scores.
    fn detect(&mut self, picture: &[f32]) -> Option<(&[f32], &[f32])>;
    /// Points model: 256 x 256 RGB (0..1) to 478 points (x, y, z in its pixels) and how sure it is
    /// (0..1) that this is a face.
    fn points(&mut self, picture: &[f32]) -> Option<(&[f32], f32)>;
}

const DETECTOR_SIZE: usize = 128;
const POINTS_SIZE: usize = 256;
const POINTS: usize = 478;
/// Least certainty for a face, for either model (MediaPipe's default).
const SURE: f32 = 0.5;
/// Room around the face in the square given to the points model.
const MARGIN: f32 = 1.5;
/// Boxes that overlap the best one this much are the same face.
const SAME_FACE: f32 = 0.3;
/// The points of the outer eye corners: the line that says how the head is turned.
const EYES: [usize; 2] = [33, 263];

/// A face in one picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    /// The 478 points in pixels of the upright picture (y down).
    pub mesh: Vec<[f32; 2]>,
}

pub struct Tracker<M> {
    models: M,
    look: Option<Square>,
    input: Vec<f32>,
    /// The detector ran for the last picture.
    pub searched: bool,
    /// Degrees a level line is turned in the upright picture ([`crate::Level`]): the detector only
    /// knows faces that are about upright, so it looks along this. A face is found however the
    /// phone is held.
    pub lean: f32,
}

impl<M: Models> Tracker<M> {
    pub fn new(models: M) -> Self {
        Self { models, look: None, input: Vec::new(), searched: false, lean: 0.0 }
    }

    /// The face in `picture`, which needs turning `turn` quarter turns clockwise to be upright.
    pub fn next(&mut self, picture: &Yuv, turn: u8) -> Option<Face> {
        self.searched = self.look.is_none();
        let square = match self.look.take() {
            Some(s) => s,
            None => self.search(picture, turn)?,
        };
        picture.cut(&square, POINTS_SIZE, Outside::Stretch, [0.0, 1.0], &mut self.input);
        let (raw, sure) = self.models.points(&self.input)?;
        if sure < SURE || raw.len() < POINTS * 3 {
            return None;
        }
        let scale = 1.0 / POINTS_SIZE as f32;
        let mesh: Vec<[f32; 2]> = raw.chunks_exact(3).take(POINTS).map(|p| square.to_picture([p[0] * scale, p[1] * scale])).collect();
        self.look = around(&mesh);
        let (w, h) = (picture.width as f32, picture.height as f32);
        Some(Face { mesh: mesh.into_iter().map(|p| upright(p, w, h, turn)).collect() })
    }

    fn search(&mut self, picture: &Yuv, turn: u8) -> Option<Square> {
        let (w, h) = (picture.width as f32, picture.height as f32);
        let whole = Square { centre: [w / 2.0, h / 2.0], side: w.max(h), angle: self.lean.to_radians() - FRAC_PI_2 * f32::from(turn % 4) };
        picture.cut(&whole, DETECTOR_SIZE, Outside::Black, [-1.0, 1.0], &mut self.input);
        let (boxes, scores) = self.models.detect(&self.input)?;
        let found = best_box(boxes, scores)?;
        let [right, left] = found.eyes.map(|p| whole.to_picture(p));
        Some(Square {
            centre: whole.to_picture(found.centre),
            side: found.size[0].max(found.size[1]) * whole.side * MARGIN,
            angle: (left[1] - right[1]).atan2(left[0] - right[0]),
        })
    }
}

/// The square to look in next: around all points, level with the eyes.
fn around(mesh: &[[f32; 2]]) -> Option<Square> {
    let [a, b] = [*mesh.get(EYES[0])?, *mesh.get(EYES[1])?];
    let angle = (b[1] - a[1]).atan2(b[0] - a[0]);
    let (sin, cos) = angle.sin_cos();
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for [x, y] in mesh {
        let level = [x * cos + y * sin, y * cos - x * sin];
        for i in 0..2 {
            lo[i] = lo[i].min(level[i]);
            hi[i] = hi[i].max(level[i]);
        }
    }
    let [cx, cy] = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let side = (hi[0] - lo[0]).max(hi[1] - lo[1]) * MARGIN;
    (side.is_finite() && side > 1.0).then_some(Square { centre: [cx * cos - cy * sin, cx * sin + cy * cos], side, angle })
}

fn upright([x, y]: [f32; 2], w: f32, h: f32, turn: u8) -> [f32; 2] {
    match turn % 4 {
        1 => [h - y, x],
        2 => [w - x, h - y],
        3 => [y, w - x],
        _ => [x, y],
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Found {
    centre: [f32; 2],
    size: [f32; 2],
    /// The person's right eye, then the left.
    eyes: [[f32; 2]; 2],
}

/// Where each of the detector's 896 boxes starts from: 2 on every cell of a 16 x 16 grid, then 6
/// on every cell of an 8 x 8 grid.
fn anchor(i: usize) -> [f32; 2] {
    let (cell, grid) = if i < 512 { (i / 2, 16) } else { ((i - 512) / 6, 8) };
    [((cell % grid) as f32 + 0.5) / grid as f32, ((cell / grid) as f32 + 0.5) / grid as f32]
}

/// The most certain face, averaged with the boxes that overlap it (weighted by certainty), so the
/// square doesn't jump between neighbouring boxes.
fn best_box(boxes: &[f32], scores: &[f32]) -> Option<Found> {
    let sure = |s: f32| 1.0 / (1.0 + (-s.clamp(-100.0, 100.0)).exp());
    let read = |i: usize| -> Option<[f32; 8]> {
        let b = boxes.get(i * 16..i * 16 + 8)?;
        let a = anchor(i);
        let n = DETECTOR_SIZE as f32;
        Some([a[0] + b[0] / n, a[1] + b[1] / n, b[2] / n, b[3] / n, a[0] + b[4] / n, a[1] + b[5] / n, a[0] + b[6] / n, a[1] + b[7] / n])
    };
    let (best, top) = scores.iter().copied().map(sure).enumerate().max_by(|a, b| a.1.total_cmp(&b.1))?;
    if top < SURE {
        return None;
    }
    let lead = read(best)?;
    let (mut sum, mut weight) = ([0.0; 8], 0.0);
    for (i, s) in scores.iter().copied().map(sure).enumerate().filter(|(_, s)| *s >= SURE) {
        let b = read(i)?;
        if i == best || overlap(&lead, &b) > SAME_FACE {
            weight += s;
            for (total, v) in sum.iter_mut().zip(b) {
                *total += s * v;
            }
        }
    }
    let [x, y, w, h, rx, ry, lx, ly] = sum.map(|v| v / weight);
    (w > 0.0 && h > 0.0).then_some(Found { centre: [x, y], size: [w, h], eyes: [[rx, ry], [lx, ly]] })
}

/// Shared area of two boxes (centre, size) over their joint area.
fn overlap(a: &[f32; 8], b: &[f32; 8]) -> f32 {
    let side = |i: usize| {
        let end = (a[i] + a[i + 2] / 2.0).min(b[i] + b[i + 2] / 2.0);
        let start = (a[i] - a[i + 2] / 2.0).max(b[i] - b[i + 2] / 2.0);
        (end - start).max(0.0)
    };
    let shared = side(0) * side(1);
    shared / (a[2] * a[3] + b[2] * b[3] - shared).max(f32::EPSILON)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Models that see a face in the middle of the picture, as long as it's `there`.
    struct Fake {
        there: bool,
        searches: usize,
        boxes: Vec<f32>,
        scores: Vec<f32>,
        mesh: Vec<f32>,
    }

    impl Fake {
        fn new() -> Self {
            let mut f = Fake { there: true, searches: 0, boxes: vec![0.0; 896 * 16], scores: vec![-50.0; 896], mesh: vec![128.0; POINTS * 3] };
            // Cell (7, 7) of the 16 grid, centre 7.5/16: moved to the middle, 32 px wide.
            let i = (7 * 16 + 7) * 2;
            f.boxes[i * 16..i * 16 + 8].copy_from_slice(&[4.0, 4.0, 32.0, 32.0, -4.0, 0.0, 12.0, 0.0]);
            f.scores[i] = 4.0;
            for (point, at) in [(33, [90.0, 100.0]), (263, [166.0, 100.0]), (10, [128.0, 40.0]), (152, [128.0, 210.0])] {
                f.mesh[point * 3..point * 3 + 2].copy_from_slice(&at);
            }
            f
        }
    }

    impl Models for Fake {
        fn detect(&mut self, picture: &[f32]) -> Option<(&[f32], &[f32])> {
            assert_eq!(picture.len(), 128 * 128 * 3);
            self.searches += 1;
            if !self.there {
                self.scores.fill(-50.0);
            }
            Some((&self.boxes, &self.scores))
        }
        fn points(&mut self, picture: &[f32]) -> Option<(&[f32], f32)> {
            assert_eq!(picture.len(), 256 * 256 * 3);
            Some((&self.mesh, if self.there { 0.98 } else { 0.02 }))
        }
    }

    fn grey<'a>(y: &'a [u8], uv: &'a [u8], width: usize, height: usize) -> Yuv<'a> {
        Yuv { width, height, y, y_stride: width, u: uv, v: uv, uv_stride: width / 2, uv_step: 1 }
    }

    #[test]
    fn it_searches_once_then_follows() {
        let (y, uv) = (vec![90; 64 * 48], vec![128; 32 * 24]);
        let p = grey(&y, &uv, 64, 48);
        let mut t = Tracker::new(Fake::new());
        for _ in 0..5 {
            assert!(t.next(&p, 0).is_some());
        }
        assert_eq!(t.models.searches, 1);
        t.models.there = false;
        assert!(t.next(&p, 0).is_none(), "the points model saw it go");
        assert!(t.next(&p, 0).is_none() && t.searched, "the detector looks again");
        assert_eq!(t.models.searches, 2);
    }

    #[test]
    fn the_face_is_upright_however_the_camera_is_turned() {
        // Eyes level and the right eye on the picture's left, whatever the sensor's angle.
        for turn in 0..4 {
            let (w, h) = if turn % 2 == 0 { (64, 48) } else { (48, 64) };
            let (y, uv) = (vec![90; w * h], vec![128; w * h / 4]);
            let face = Tracker::new(Fake::new()).next(&grey(&y, &uv, w, h), turn).unwrap();
            let [a, b, top, chin] = [33, 263, 10, 152].map(|i| face.mesh[i]);
            assert!((a[1] - b[1]).abs() < 0.01 && b[0] > a[0], "turn {turn}: {a:?} {b:?}");
            assert!(chin[1] > top[1], "turn {turn}");
        }
    }

    #[test]
    fn it_searches_along_the_horizon() {
        let (y, uv) = (vec![90; 64 * 64], vec![128; 32 * 32]);
        let mut t = Tracker::new(Fake::new());
        t.lean = 90.0;
        // The fake face is upright in whatever square it's shown: a sideways phone sees it turned.
        let face = t.next(&grey(&y, &uv, 64, 64), 0).unwrap();
        let [a, b] = [33, 263].map(|i| face.mesh[i]);
        assert!((a[0] - b[0]).abs() < 0.01 && b[1] > a[1], "{a:?} {b:?}");
    }

    #[test]
    fn anchors_cover_the_picture() {
        assert_eq!(anchor(0), [0.5 / 16.0; 2]);
        assert_eq!(anchor(511), [15.5 / 16.0; 2]);
        assert_eq!(anchor(512), [0.5 / 8.0; 2]);
        assert_eq!(anchor(895), [7.5 / 8.0; 2]);
    }

    #[test]
    fn nothing_certain_is_no_face() {
        assert_eq!(best_box(&vec![0.0; 896 * 16], &[-3.0; 896]), None);
    }

    #[test]
    fn the_next_look_is_level_with_the_eyes() {
        let mut mesh = vec![[50.0, 50.0]; POINTS];
        mesh[33] = [40.0, 40.0];
        mesh[263] = [60.0, 60.0];
        let s = around(&mesh).unwrap();
        assert!((s.angle - std::f32::consts::FRAC_PI_4).abs() < 1e-5);
        assert!((s.centre[0] - 50.0).abs() < 1e-3 && (s.centre[1] - 50.0).abs() < 1e-3);
    }
}
