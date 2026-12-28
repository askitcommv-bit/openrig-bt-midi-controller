//! How far the phone itself leans, so it can be taken out of the head's tilt.
//!
//! The gravity sensor's readings come in between pictures; [`Level::lean_at`] gives the lean at the
//! moment a picture was taken, not the newest one, so a phone that shakes doesn't shake the value.

use std::collections::VecDeque;

/// Readings kept: far more than the age of any picture.
const KEEP: usize = 64;
/// Below this share of gravity along the screen the phone lies nearly flat, and which way it leans
/// means nothing.
const FLAT: f32 = 0.3;

#[derive(Debug, Clone, Default)]
pub struct Level {
    /// (time in ns, which way is up: device axes, x right and y up along the screen, z out of it)
    readings: VecDeque<(i64, [f32; 3])>,
    last: Option<f32>,
}

impl Level {
    pub fn push(&mut self, at_ns: i64, up: [f32; 3]) {
        if self.readings.len() == KEEP {
            self.readings.pop_front();
        }
        self.readings.push_back((at_ns, up));
    }

    /// Degrees a level line is turned in the front camera's upright picture (as
    /// [`Source::HeadTilt`](crate::Source::HeadTilt) measures it), with the screen shown turned
    /// `display_turn` quarter turns (Android's `Display.getRotation`). A phone lying flat keeps
    /// its last lean; `None` before the first reading.
    pub fn lean_at(&mut self, at_ns: i64, display_turn: u8) -> Option<f32> {
        let after = self.readings.partition_point(|r| r.0 < at_ns);
        let up = match (after.checked_sub(1).and_then(|i| self.readings.get(i)), self.readings.get(after)) {
            (Some(a), Some(b)) => {
                let k = (at_ns - a.0) as f32 / (b.0 - a.0).max(1) as f32;
                [0, 1, 2].map(|i| a.1[i] + (b.1[i] - a.1[i]) * k)
            }
            (Some(r), None) | (None, Some(r)) => r.1,
            (None, None) => return None,
        };
        let [x, y] = match display_turn % 4 {
            0 => [up[0], up[1]],
            1 => [-up[1], up[0]],
            2 => [-up[0], -up[1]],
            _ => [up[1], -up[0]],
        };
        if x.hypot(y) >= FLAT * x.hypot(y).hypot(up[2]).max(1e-3) {
            // The front camera looks back at the player, so the device's right is the picture's left.
            self.last = Some((-x).atan2(y).to_degrees());
        }
        self.last
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::measure::{tests::face, Source};

    const G: f32 = 9.81;

    /// Which way is up for a phone leaning `degrees` clockwise as the player sees it.
    fn up(degrees: f32) -> [f32; 3] {
        let (s, c) = degrees.to_radians().sin_cos();
        [-G * s, G * c, 0.0]
    }

    #[test]
    fn a_leaning_phone_does_not_tilt_the_head() {
        // The head is upright; the phone leans clockwise as the player sees it. The camera looks
        // the other way, so it leans anticlockwise to it and the face turns clockwise in the picture.
        for lean in [-40.0_f32, -10.0, 0.0, 25.0] {
            let mut l = Level::default();
            l.push(0, up(lean));
            let in_picture = l.lean_at(0, 0).unwrap();
            assert!((in_picture - lean).abs() < 0.01, "{lean}: {in_picture}");
            let seen = face(60.0, 0.3, lean);
            assert!(Source::HeadTilt.measure(&seen.turned(-in_picture)).unwrap().abs() < 0.05);
            let tilted = face(60.0, 0.3, lean + 15.0);
            assert!((Source::HeadTilt.measure(&tilted.turned(-in_picture)).unwrap() - 15.0).abs() < 0.05);
        }
    }

    #[test]
    fn level_is_level_on_every_side() {
        // Android's rotation 1: the device turned anticlockwise, its right side up.
        for (turn, up) in [(0, [0.0, G, 0.0]), (1, [G, 0.0, 0.0]), (2, [0.0, -G, 0.0]), (3, [-G, 0.0, 0.0])] {
            let mut l = Level::default();
            l.push(0, up);
            assert!(l.lean_at(0, turn).unwrap().abs() < 0.01, "turn {turn}");
        }
    }

    #[test]
    fn the_lean_is_the_one_when_the_picture_was_taken() {
        let mut l = Level::default();
        for i in 0..100 {
            l.push(i * 10_000_000, up(i as f32 / 10.0));
        }
        assert!((l.lean_at(705_000_000, 0).unwrap() - 7.05).abs() < 0.01);
        assert!((l.lean_at(5_000_000_000, 0).unwrap() - 9.9).abs() < 0.01, "newer than every reading");
    }

    #[test]
    fn a_flat_phone_keeps_its_last_lean() {
        let mut l = Level::default();
        assert_eq!(l.lean_at(0, 0), None);
        l.push(0, up(12.0));
        l.lean_at(0, 0);
        l.push(10, [0.5, -0.5, G]);
        assert!((l.lean_at(10, 0).unwrap() - 12.0).abs() < 0.01);
    }
}
