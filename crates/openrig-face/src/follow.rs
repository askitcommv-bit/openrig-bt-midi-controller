//! A control that follows one movement: the player's range, smoothing, and a lost face.

use crate::{OneEuro, Points, Response, Source};

/// The player's own range, from "Set my range": the measurement at rest and at full reach.
/// `full` may be below `rest` (a tilt to the other side).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    pub rest: f32,
    pub full: f32,
}

impl Span {
    /// `None` when the two are too close to tell a movement from noise: ask the player again.
    pub fn new(source: Source, rest: f32, full: f32) -> Option<Self> {
        (rest.is_finite() && full.is_finite() && (full - rest).abs() >= source.min_span()).then_some(Self { rest, full })
    }

    /// Where `raw` sits on the control's travel, unclamped. A centred source rests at 0.5 and has
    /// the same reach both ways, always rising towards the picture's right.
    fn place(&self, source: Source, raw: f32) -> f32 {
        if source.centred() {
            0.5 + 0.5 * (raw - self.rest) / (self.full - self.rest).abs()
        } else {
            (raw - self.rest) / (self.full - self.rest)
        }
    }
}

/// What a control does when the face is gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lost {
    /// Keeps its last value.
    #[default]
    Hold,
    /// Glides back to where the movement starts.
    BackToStart,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Output {
    /// 0..1 of the control's travel.
    pub value: f32,
    /// The face is in view.
    pub tracked: bool,
}

/// A face missing for less than this is a blink of the tracker, not a lost face.
const GRACE_S: f64 = 0.25;
/// Seconds the glide back to the start takes from full travel.
const GLIDE_S: f32 = 0.6;

#[derive(Debug, Clone)]
pub struct Follower {
    pub source: Source,
    pub span: Span,
    pub response: Response,
    pub lost: Lost,
    filter: OneEuro,
    value: Option<f32>,
    seen: f64,
    updated: f64,
}

impl Follower {
    pub fn new(source: Source, span: Span) -> Self {
        Self { source, span, response: Response::default(), lost: Lost::default(), filter: OneEuro::default(), value: None, seen: 0.0, updated: 0.0 }
    }

    /// One camera frame taken at `t` seconds; `None` when it shows no face. Gives nothing until
    /// the first face, so switching a control on never sends a made-up value.
    pub fn frame(&mut self, points: Option<&Points>, t: f64) -> Option<Output> {
        let raw = points.and_then(|p| self.source.measure(p));
        let dt = (t - self.updated).max(0.0) as f32;
        self.updated = t;
        if let Some(raw) = raw {
            if self.value.is_some() && t - self.seen > GRACE_S {
                // Back after a real gap: carry on from the value being sent, without a jump.
                self.filter.reset();
                self.filter.next(self.value.unwrap_or(0.0), t - f64::from(dt), self.response);
            }
            self.seen = t;
            let x = self.span.place(self.source, raw).clamp(0.0, 1.0);
            self.value = Some(self.filter.next(x, t, self.response).clamp(0.0, 1.0));
            return self.value.map(|value| Output { value, tracked: true });
        }
        let value = self.value?;
        let gone = t - self.seen > GRACE_S;
        if gone && self.lost == Lost::BackToStart {
            let start = if self.source.centred() { 0.5 } else { 0.0 };
            let step = dt / GLIDE_S;
            self.value = Some(value + (start - value).clamp(-step, step));
        }
        self.value.map(|value| Output { value, tracked: !gone })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::measure::tests::face;

    const FRAME: f64 = 1.0 / 30.0;

    /// Feeds `frames` frames of the same picture; returns the last output.
    fn feed(f: &mut Follower, t: &mut f64, frames: usize, p: Option<Points>) -> Option<Output> {
        let mut out = None;
        for _ in 0..frames {
            *t += FRAME;
            out = f.frame(p.as_ref(), *t);
        }
        out
    }

    fn mouth() -> Follower {
        Follower::new(Source::Mouth, Span::new(Source::Mouth, 0.05, 0.65).unwrap())
    }

    #[test]
    fn the_players_range_is_the_whole_travel() {
        let (mut f, mut t) = (mouth(), 0.0);
        for (open, want) in [(0.05, 0.0), (0.65, 1.0), (0.35, 0.5), (0.0, 0.0), (0.9, 1.0)] {
            let v = feed(&mut f, &mut t, 60, Some(face(60.0, open, 0.0))).unwrap().value;
            assert!((v - want).abs() < 0.01, "open {open}: {v}");
        }
    }

    #[test]
    fn tilt_rests_in_the_middle_and_reaches_both_ways() {
        // Whichever side the player tilted to while setting the range.
        for full in [22.0, -18.0] {
            let mut f = Follower::new(Source::HeadTilt, Span::new(Source::HeadTilt, 2.0, full).unwrap());
            let mut t = 0.0;
            for (deg, want) in [(2.0, 0.5), (22.0, 1.0), (-18.0, 0.0)] {
                let v = feed(&mut f, &mut t, 60, Some(face(60.0, 0.1, deg))).unwrap().value;
                assert!((v - want).abs() < 0.01, "{deg} degrees: {v}");
            }
        }
    }

    #[test]
    fn a_range_too_small_is_refused() {
        assert_eq!(Span::new(Source::Mouth, 0.05, 0.1), None);
        assert_eq!(Span::new(Source::HeadTilt, 0.0, -4.0), None);
        assert_eq!(Span::new(Source::Mouth, f32::NAN, 0.5), None);
    }

    #[test]
    fn nothing_is_sent_before_the_first_face() {
        let (mut f, mut t) = (mouth(), 0.0);
        assert_eq!(feed(&mut f, &mut t, 30, None), None);
    }

    #[test]
    fn a_lost_face_holds_the_value() {
        let (mut f, mut t) = (mouth(), 0.0);
        let before = feed(&mut f, &mut t, 60, Some(face(60.0, 0.5, 0.0))).unwrap();
        assert!(before.tracked);
        assert_eq!(feed(&mut f, &mut t, 3, None), Some(before), "a short gap is not a lost face");
        assert_eq!(feed(&mut f, &mut t, 90, None), Some(Output { tracked: false, ..before }));
    }

    #[test]
    fn a_lost_face_can_glide_back() {
        let (mut f, mut t) = (mouth(), 0.0);
        f.lost = Lost::BackToStart;
        let mut last = feed(&mut f, &mut t, 60, Some(face(60.0, 0.65, 0.0))).unwrap().value;
        for _ in 0..60 {
            let v = feed(&mut f, &mut t, 1, None).unwrap().value;
            assert!(v <= last && last - v < 0.07, "a jump from {last} to {v}");
            last = v;
        }
        assert_eq!(last, 0.0);
    }

    #[test]
    fn a_face_that_returns_does_not_jump() {
        let (mut f, mut t) = (mouth(), 0.0);
        f.response = Response::Smooth;
        let held = feed(&mut f, &mut t, 60, Some(face(60.0, 0.65, 0.0))).unwrap().value;
        feed(&mut f, &mut t, 60, None);
        let first = feed(&mut f, &mut t, 1, Some(face(60.0, 0.05, 0.0))).unwrap().value;
        assert!(first > 0.2 && first < held, "from {held} to {first} in one frame");
    }
}
