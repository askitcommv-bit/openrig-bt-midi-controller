//! Smoothing that is steady while the player is still and quick when they move: the 1€ filter
//! (Casiez, Roussel, Vogel: "1€ Filter", CHI 2012), written from the paper.

use std::f32::consts::TAU;

/// How eagerly a control follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(rename_all = "snake_case"))]
pub enum Response {
    Smooth,
    #[default]
    Balanced,
    Fast,
}

impl Response {
    /// (cutoff in Hz while still, how much each unit per second raises it). Values are 0..1 of
    /// the player's travel, so they mean the same for every movement.
    fn tuning(self) -> (f32, f32) {
        match self {
            Response::Smooth => (0.8, 1.5),
            Response::Balanced => (1.5, 4.0),
            Response::Fast => (4.0, 10.0),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct OneEuro {
    /// Value, speed, time (seconds).
    last: Option<(f32, f32, f64)>,
}

fn alpha(cutoff: f32, dt: f32) -> f32 {
    let r = TAU * cutoff * dt;
    r / (r + 1.0)
}

impl OneEuro {
    pub fn reset(&mut self) {
        self.last = None;
    }

    /// Carries on from `x`, seen at the same time as the last value.
    pub fn catch_up(&mut self, x: f32) {
        if let Some((value, _, _)) = &mut self.last {
            *value = x;
        }
    }

    /// The smoothed value for `x` seen at `t` seconds. Frames may come at any rate.
    pub fn next(&mut self, x: f32, t: f64, response: Response) -> f32 {
        let Some((value, speed, before)) = self.last else {
            self.last = Some((x, 0.0, t));
            return x;
        };
        let dt = (t - before) as f32;
        if dt <= 0.0 {
            return value;
        }
        let speed = speed + alpha(1.0, dt) * ((x - value) / dt - speed);
        let (still, per_speed) = response.tuning();
        let value = value + alpha(still + per_speed * speed.abs(), dt) * (x - value);
        self.last = Some((value, speed, t));
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Response; 3] = [Response::Smooth, Response::Balanced, Response::Fast];

    /// Milliseconds until a jump from 0 to 1 has passed 90%, at `fps`.
    fn rise(response: Response, fps: f64) -> f64 {
        let mut f = OneEuro::default();
        f.next(0.0, 0.0, response);
        (1..).map(|i| f64::from(i) / fps).find(|t| f.next(1.0, *t, response) > 0.9).unwrap() * 1000.0
    }

    /// Peak-to-peak wobble left of a still player whose tracker jitters by +-1%.
    fn wobble(response: Response) -> f32 {
        let mut f = OneEuro::default();
        let (mut lo, mut hi) = (1.0f32, 0.0f32);
        for i in 0..300 {
            // A fixed pseudo-random pattern, so the test always sees the same noise.
            let noise = ((i * 7919 % 101) as f32 / 50.0 - 1.0) * 0.01;
            let v = f.next(0.5 + noise, f64::from(i) / 30.0, response);
            if i > 60 {
                (lo, hi) = (lo.min(v), hi.max(v));
            }
        }
        hi - lo
    }

    #[test]
    fn faster_settings_arrive_sooner() {
        let r = ALL.map(|r| rise(r, 30.0));
        assert!(r[0] > r[1] && r[1] >= r[2], "{r:?}");
        assert!(r[1] <= 140.0 && r[2] <= 70.0, "{r:?}");
    }

    #[test]
    fn smoother_settings_wobble_less() {
        let w = ALL.map(wobble);
        assert!(w[0] < w[1] && w[1] < w[2], "{w:?}");
        // Balanced: under one MIDI step (1/127) for a still player.
        assert!(w[1] < 1.0 / 127.0, "{w:?}");
    }

    #[test]
    fn a_slow_camera_still_arrives() {
        for r in ALL {
            assert!(rise(r, 12.0) < 700.0);
        }
    }

    #[test]
    fn a_repeated_time_changes_nothing() {
        let mut f = OneEuro::default();
        f.next(0.2, 1.0, Response::Fast);
        assert_eq!(f.next(0.9, 1.0, Response::Fast), 0.2);
    }
}
