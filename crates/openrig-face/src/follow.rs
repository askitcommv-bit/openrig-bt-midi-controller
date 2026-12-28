//! A control that follows one movement: the player's range, smoothing, and a lost face.

use crate::{Ahead, OneEuro, Points, Response, Source};

/// The player's own range, from "Set my range": the measurement at rest and at full reach.
/// `full` may be below `rest` (a tilt to the other side).
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Span {
    pub rest: f32,
    pub full: f32,
}

impl Span {
    /// A range that suits most faces, until the player sets their own.
    pub fn usual(source: Source) -> Self {
        match source {
            Source::Mouth => Self { rest: 0.05, full: 0.6 },
            Source::HeadTilt => Self { rest: 0.0, full: 20.0 },
        }
    }

    /// This range made safe to use, whatever a file said.
    pub fn sane(self, source: Source) -> Self {
        let [lo, hi] = source.reach();
        let near = lo - (hi - lo)..=hi + (hi - lo);
        let ok = near.contains(&self.rest) && near.contains(&self.full);
        Some(self).filter(|_| ok).and_then(|s| Self::new(source, s.rest, s.full)).unwrap_or(Self::usual(source))
    }

    /// `None` when the two are too close to tell a movement from noise: ask the player again.
    pub fn new(source: Source, rest: f32, full: f32) -> Option<Self> {
        (rest.is_finite() && full.is_finite() && (full - rest).abs() >= source.min_span()).then_some(Self { rest, full })
    }

    /// The measurements at the bottom and the top of the control's travel. A centred source rests
    /// halfway between them.
    pub fn ends(&self, source: Source) -> [f32; 2] {
        if source.centred() {
            let half = (self.full - self.rest).abs();
            [self.rest - half, self.rest + half]
        } else {
            [self.rest, self.full]
        }
    }

    /// Moves one end (0 the bottom, 1 the top) to `to`; the other stays. It stops before the two
    /// get too close or change places.
    pub fn with_end(&self, source: Source, end: usize, to: f32) -> Self {
        let mut ends = self.ends(source);
        let least = source.min_span() * if source.centred() { 2.0 } else { 1.0 };
        let side = (ends[end] - ends[1 - end]).signum();
        ends[end] = ends[1 - end] + side * ((to - ends[1 - end]) * side).max(least);
        if source.centred() {
            Self { rest: (ends[0] + ends[1]) / 2.0, full: ends[1] }
        } else {
            Self { rest: ends[0], full: ends[1] }
        }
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
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize), serde(rename_all = "snake_case"))]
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
    /// The movement is measured mirrored: it goes the other way through the range, which stays
    /// where it is.
    pub swapped: bool,
    pub response: Response,
    pub lost: Lost,
    /// Seconds to look ahead while the player moves ([`Ahead`]); 0 for not at all. The time from
    /// the movement to its value makes up for exactly that delay.
    pub ahead: f32,
    guess: Ahead,
    filter: OneEuro,
    value: Option<f32>,
    seen: f64,
    updated: f64,
}

impl Follower {
    pub fn new(source: Source, span: Span) -> Self {
        Self { source, span, swapped: false, response: Response::default(), lost: Lost::default(), ahead: 0.0, guess: Ahead::default(), filter: OneEuro::default(), value: None, seen: 0.0, updated: 0.0 }
    }

    /// The movement in `points`, as the range sees it.
    pub fn measure(&self, points: &Points) -> Option<f32> {
        let raw = self.source.measure(points)?;
        let [lo, hi] = self.source.reach();
        Some(if self.swapped { lo + hi - raw } else { raw })
    }

    /// One camera frame taken at `t` seconds; `None` when it shows no face. Gives nothing until
    /// the first face, so switching a control on never sends a made-up value.
    pub fn frame(&mut self, points: Option<&Points>, t: f64) -> Option<Output> {
        let raw = points.and_then(|p| self.measure(p));
        let dt = (t - self.updated).max(0.0) as f32;
        self.updated = t;
        if let Some(raw) = raw {
            if self.value.is_some() && t - self.seen > GRACE_S {
                // Back after a real gap: carry on from the value being sent, without a jump.
                self.guess.reset();
                self.filter.reset();
                self.filter.next(self.value.unwrap_or(0.0), t - f64::from(dt), self.response);
            }
            self.seen = t;
            let place = self.span.place(self.source, raw);
            let x = place.clamp(0.0, 1.0);
            let mut value = self.filter.next(x, t, self.response);
            let (guess, sure) = self.guess.next(place, t, self.ahead);
            if self.ahead > 0.0 && sure > 0.0 {
                // While moving, the measurement itself leads and the smoothing keeps up with it.
                self.filter.catch_up(value + sure * (x - value));
                value += sure * (guess.clamp(0.0, 1.0) - value);
            }
            self.value = Some(value.clamp(0.0, 1.0));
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
    fn one_end_moves_and_the_other_stays() {
        let m = Span { rest: 0.1, full: 0.6 };
        assert_eq!(m.with_end(Source::Mouth, 1, 0.8).ends(Source::Mouth), [0.1, 0.8]);
        let close = m.with_end(Source::Mouth, 0, 0.9).ends(Source::Mouth);
        assert!((close[0] - 0.48).abs() < 1e-4 && close[1] == 0.6, "stops short of the other end: {close:?}");
        let t = Span { rest: 0.0, full: 20.0 }.with_end(Source::HeadTilt, 0, -30.0);
        assert_eq!((t.ends(Source::HeadTilt), t.rest), ([-30.0, 20.0], -5.0));
        assert_eq!(t.with_end(Source::HeadTilt, 1, -40.0).ends(Source::HeadTilt), [-30.0, -18.0]);
        // Set by tilting to the other side: the same ends.
        assert_eq!(Span { rest: 0.0, full: -20.0 }.ends(Source::HeadTilt), [-20.0, 20.0]);
        let back = Span { rest: 0.6, full: 0.1 }.with_end(Source::Mouth, 1, 0.9).ends(Source::Mouth);
        assert!(back[0] == 0.6 && (back[1] - 0.48).abs() < 1e-4, "a reversed range stays reversed: {back:?}");
    }

    /// Opens the mouth from 20% to 80% in 0.2 s and stops, as people move (slow, fast, slow), with
    /// a little tracker noise, at 60 pictures a second that take `late` seconds to arrive. Gives how
    /// late the value passes the middle, and how far it shoots over, in the whole travel.
    fn opening(response: Response, ahead: f32, late: f64) -> (f64, f32) {
        let mut f = Follower::new(Source::Mouth, Span::new(Source::Mouth, 0.0, 1.0).unwrap());
        (f.response, f.ahead) = (response, ahead);
        let truth = |t: f64| {
            let k = ((t - 1.0) / 0.2).clamp(0.0, 1.0) as f32;
            0.2 + 0.6 * k * k * k * (10.0 - 15.0 * k + 6.0 * k * k)
        };
        let (mut passed, mut most, mut before) = (None, 0.0f32, 0.2);
        for i in 0..120 {
            let t = f64::from(i) / 60.0;
            let noise = ((i * 7919 % 101) as f32 / 50.0 - 1.0) * 0.004;
            let v = f.frame(Some(&face(60.0, truth(t) + noise, 0.0)), t).unwrap().value;
            if passed.is_none() && v >= 0.5 {
                // Between two pictures: where the line crosses the middle.
                passed = Some(t - f64::from((v - 0.5) / (v - before)) / 60.0 + late - 1.1);
            }
            (most, before) = (most.max(v - 0.8), v);
        }
        (passed.unwrap(), most)
    }

    #[test]
    fn looking_ahead_hides_most_of_the_delay() {
        for response in [Response::Smooth, Response::Balanced, Response::Fast] {
            let (plain, _) = opening(response, 0.0, 0.043);
            let (late, over) = opening(response, 0.043, 0.043);
            println!("{response:?}: {:.0} ms late without, {:.0} ms with, over by {over:.3}", plain * 1e3, late * 1e3);
            assert!(late.abs() < 0.02 && late < plain / 2.0, "{response:?}: {plain} {late}");
            assert!(over < 0.06, "{response:?} shoots over by {over}");
        }
    }

    #[test]
    fn looking_ahead_leaves_a_still_face_still() {
        let (mut plain, mut ahead) = (mouth(), mouth());
        ahead.ahead = 0.04;
        for i in 0..300 {
            let noise = ((i * 7919 % 101) as f32 / 50.0 - 1.0) * 0.004;
            let (p, t) = (face(60.0, 0.35 + noise, 0.0), f64::from(i) / 60.0);
            let [a, b] = [&mut plain, &mut ahead].map(|f| f.frame(Some(&p), t).unwrap().value);
            assert!((a - b).abs() < 0.004, "picture {i}: {a} {b}");
        }
    }

    #[test]
    fn swapped_runs_the_other_way() {
        let mut f = Follower::new(Source::HeadTilt, Span::new(Source::HeadTilt, 0.0, 20.0).unwrap());
        let mut t = 0.0;
        let mut at = |f: &mut Follower, tilt: f32| feed(f, &mut t, 60, Some(face(60.0, 0.1, tilt))).unwrap().value;
        let (left, right) = (at(&mut f, -10.0), at(&mut f, 10.0));
        assert!((left - 0.25).abs() < 0.01 && (right - 0.75).abs() < 0.01, "{left} {right}");
        f.swapped = true;
        assert!((at(&mut f, -10.0) - right).abs() < 0.01 && (at(&mut f, 10.0) - left).abs() < 0.01);
        assert!((at(&mut f, 0.0) - 0.5).abs() < 0.01, "straight stays in the middle");
        assert_eq!(f.span.ends(f.source), [-20.0, 20.0], "the range stays where it is");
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
