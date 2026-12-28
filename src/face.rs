//! Motion controls: the player's mouth or head, seen by the front camera, sent as MIDI.
//!
//! [`Session::frame`] runs on the camera thread and sends straight from there, so the screen's own
//! drawing never holds a value up. The app hands over what to follow with [`Session::set`] and
//! reads back where each control is with [`Session::view`]. The desktop preview plays a made-up
//! face.

use crate::midi;
use crate::model::{Continuous, Motion, Range};
use openrig_face::{Follower, Points, Source, Span};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How far back the numbers on screen look.
const WINDOW: Duration = Duration::from_secs(3);
/// No picture for this long: the camera hasn't started, or has stopped.
const STALLED: Duration = Duration::from_secs(1);
/// The furthest a movement is guessed ahead: further, and stops overshoot.
const MOST_AHEAD: Duration = Duration::from_millis(45);

/// One control to follow the face with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Setup {
    /// The layout control it belongs to.
    pub id: u32,
    pub motion: Motion,
    pub target: Continuous,
    pub range: Range,
    /// Switched on, in play mode: only then it sends.
    pub sends: bool,
}

#[derive(Debug, Clone)]
struct Control {
    setup: Setup,
    follower: Follower,
    /// The newest measurement, before range and smoothing (what "set" buttons take).
    raw: Option<f32>,
    value: Option<f32>,
    seen: bool,
    sent: Option<u16>,
}

impl Control {
    fn new(setup: Setup) -> Self {
        let mut c = Self { setup, follower: Follower::new(setup.motion.source, setup.motion.span), raw: None, value: None, seen: false, sent: None };
        c.apply(setup);
        c
    }

    /// New settings. The movement itself carries on, so nothing jumps while a range is dragged.
    fn apply(&mut self, setup: Setup) {
        let m = setup.motion;
        if m.source != self.follower.source {
            self.follower = Follower::new(m.source, m.span);
            (self.raw, self.value) = (None, None);
        }
        let f = &mut self.follower;
        (f.span, f.swapped, f.response, f.lost) = (m.span, m.swapped, m.response, m.lost);
        // Switched on, or sending something else: the host gets the value now.
        if (setup.sends, setup.target, setup.range) != (self.setup.sends, self.setup.target, self.setup.range) {
            self.sent = None;
        }
        self.setup = setup;
    }

    /// Follows one picture. The messages, when the value moved.
    fn frame(&mut self, points: Option<&Points>, lean: Option<f32>, t: f64) -> Vec<Vec<u8>> {
        let level = self.setup.motion.source == Source::HeadTilt && self.setup.motion.ignore_phone;
        let levelled = points.zip(lean).filter(|_| level).map(|(p, lean)| p.turned(-lean));
        let points = levelled.as_ref().or(points);
        self.raw = points.and_then(|p| self.follower.measure(p));
        let now = self.follower.frame(points, t);
        self.value = now.map(|o| o.value);
        self.seen = now.is_some_and(|o| o.tracked);
        let Some(value) = self.value.filter(|_| self.setup.sends) else { return Vec::new() };
        let Range { min, max } = self.setup.range;
        let at = f32::from(min) + (f32::from(max) - f32::from(min)) * value;
        // Past half a step and a little: a still face between two steps doesn't flicker.
        if self.sent.is_some_and(|s| (at - f32::from(s)).abs() <= 0.6) {
            return Vec::new();
        }
        let raw = at.round() as u16;
        self.sent = Some(raw);
        midi::continuous(&self.setup.target, raw)
    }
}

/// One picture's times.
#[derive(Debug, Clone, Copy)]
struct Sample {
    at: Instant,
    camera: Duration,
    tracking: Duration,
    total: Duration,
    face: bool,
}

/// A time over the last few seconds: the usual one, and the one only 1 in 20 is slower than.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Times {
    pub usual_ms: f32,
    pub slow_ms: f32,
}

impl Times {
    fn of(times: impl Iterator<Item = Duration>) -> Self {
        let mut ms: Vec<f32> = times.map(|d| d.as_secs_f32() * 1e3).collect();
        ms.sort_by(f32::total_cmp);
        let at = |share: f32| ms.get(((ms.len() as f32 * share) as usize).min(ms.len().saturating_sub(1))).copied().unwrap_or(0.0);
        Self { usual_ms: at(0.5), slow_ms: at(0.95) }
    }
}

/// The numbers for the readout and the log.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Stats {
    pub fps: f32,
    /// From the sensor starting on a picture to its MIDI handed to Bluetooth.
    pub total: Times,
    /// Of that: until the app had the picture.
    pub camera: Times,
    /// Of that: finding the face points.
    pub tracking: Times,
    /// Share of pictures with a face.
    pub seen: f32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub enum Status {
    #[default]
    Starting,
    Tracked,
    NoFace,
    Failed(String),
}

/// Where one control is.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct View {
    /// What the camera measures now, before range and smoothing.
    pub raw: Option<f32>,
    /// 0..1 of the control's travel.
    pub value: Option<f32>,
    /// The camera sees the face.
    pub seen: bool,
}

struct Inner {
    controls: Vec<Control>,
    samples: VecDeque<Sample>,
    /// Guess where a movement is heading, to hide the camera's delay.
    ahead: bool,
    failed: Option<String>,
    start: Instant,
    logged: Instant,
}

#[derive(Clone)]
pub struct Session(Arc<Mutex<Inner>>);

impl Default for Session {
    fn default() -> Self {
        let now = Instant::now();
        Session(Arc::new(Mutex::new(Inner { controls: Vec::new(), samples: VecDeque::new(), ahead: true, failed: None, start: now, logged: now })))
    }
}

impl Session {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The controls to follow the face with, and whether to look ahead. Those already there carry
    /// on with their new settings.
    pub fn set(&self, setups: &[Setup], ahead: bool) {
        let mut s = self.lock();
        s.ahead = ahead;
        s.controls.retain(|c| setups.iter().any(|x| x.id == c.setup.id));
        for x in setups {
            match s.controls.iter_mut().find(|c| c.setup.id == x.id) {
                Some(c) if c.setup == *x => {}
                Some(c) => c.apply(*x),
                None => s.controls.push(Control::new(*x)),
            }
        }
    }

    /// Takes one picture's result and sends what moved. `lean`: the phone's own, when it was taken;
    /// `taken`: when the sensor started on it.
    pub fn frame(&self, points: Option<&Points>, lean: Option<f32>, taken: Instant, [camera, tracking]: [Duration; 2], mut send: impl FnMut(&[u8])) {
        let mut s = self.lock();
        let t = taken.saturating_duration_since(s.start).as_secs_f64();
        let ahead = if s.ahead { (camera + tracking).min(MOST_AHEAD).as_secs_f32() } else { 0.0 };
        for c in &mut s.controls {
            c.follower.ahead = ahead;
            for msg in c.frame(points, lean, t) {
                send(&msg);
            }
        }
        let now = Instant::now();
        s.failed = None;
        s.samples.push_back(Sample { at: now, camera, tracking, total: now.saturating_duration_since(taken), face: points.is_some() });
        while s.samples.front().is_some_and(|f| now - f.at > WINDOW) {
            s.samples.pop_front();
        }
        if now - s.logged >= WINDOW {
            s.logged = now;
            log::info!("face {:?}", s.stats());
            if let Some((head, lean)) = points.and_then(|p| Source::HeadTilt.measure(p)).zip(lean) {
                log::info!("face tilt: picture {head:.1}, phone {lean:.1}");
            }
        }
    }

    pub fn stats(&self) -> Stats {
        self.lock().stats()
    }

    pub fn status(&self) -> Status {
        let s = self.lock();
        match (&s.failed, s.samples.back()) {
            (Some(why), _) => Status::Failed(why.clone()),
            (None, Some(last)) if last.at.elapsed() < STALLED => {
                if last.face {
                    Status::Tracked
                } else {
                    Status::NoFace
                }
            }
            _ => Status::Starting,
        }
    }

    pub fn view(&self, id: u32) -> View {
        self.lock().controls.iter().find(|c| c.setup.id == id).map(|c| View { raw: c.raw, value: c.value, seen: c.seen }).unwrap_or_default()
    }

    /// Starts the camera (the preview: a made-up face). Returns at once.
    pub fn start(&self, max_fps: i32) {
        {
            let mut s = self.lock();
            s.samples.clear();
            s.failed = None;
        }
        #[cfg(target_os = "android")]
        {
            use openrig_face::camera::{self, Event};
            let me = self.clone();
            let started = camera::start(max_fps, move |e| match e {
                Event::Frame(f) => me.frame(f.points.as_ref(), f.lean, f.taken, [f.camera, f.tracking], |msg| crate::link::send_now(msg, true)),
                Event::Failed(why) => me.lock().failed = Some(why),
            });
            if let Err(e) = started {
                self.lock().failed = Some(e);
            }
        }
        #[cfg(not(target_os = "android"))]
        self.pretend(max_fps);
    }

    pub fn stop(&self) {
        #[cfg(target_os = "android")]
        openrig_face::camera::stop();
        #[cfg(not(target_os = "android"))]
        PRETEND.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        for c in &mut self.lock().controls {
            (c.raw, c.seen) = (None, false);
        }
    }

    #[cfg(not(target_os = "android"))]
    fn pretend(&self, fps: i32) {
        use std::sync::atomic::Ordering;
        let run = PRETEND.fetch_add(1, Ordering::SeqCst) + 1;
        let me = self.clone();
        std::thread::spawn(move || {
            let start = Instant::now();
            while PRETEND.load(Ordering::SeqCst) == run {
                std::thread::sleep(Duration::from_secs(1) / fps.max(1) as u32);
                let t = start.elapsed().as_secs_f32();
                let face = pretend_face(0.3 - 0.3 * (t * 2.0).cos(), 20.0 * (t * 0.9).sin());
                let times = [Duration::from_millis(38), Duration::from_millis(12)];
                let taken = Instant::now().checked_sub(times[0] + times[1]).unwrap_or_else(Instant::now);
                me.frame(Some(&face), Some(0.0), taken, times, |_| {});
            }
        });
    }
}

#[cfg(not(target_os = "android"))]
static PRETEND: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A face with its mouth `open` (as [`Source::Mouth`] measures it), tilted by `degrees`.
#[cfg(not(target_os = "android"))]
fn pretend_face(open: f32, degrees: f32) -> Points {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let turn = |x: f32, y: f32| [320.0 + x * cos - y * sin, 240.0 + x * sin + y * cos];
    Points {
        upper_lip: turn(0.0, 70.0 - 30.0 * open),
        lower_lip: turn(0.0, 70.0 + 30.0 * open),
        left_eye: turn(-45.0, 0.0),
        right_eye: turn(45.0, 0.0),
        brow_centre: turn(0.0, -20.0),
        nose_base: turn(0.0, 40.0),
    }
}

/// One end of a control's range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Rest,
    Full,
}

/// `motion` with the pose held right now (`raw`) as one end of its range.
pub fn with_pose(motion: &Motion, end: End, raw: Option<f32>) -> Result<Span, &'static str> {
    let raw = raw.ok_or("No face right now: look at the camera and try again")?;
    let was = motion.span;
    let (rest, full) = match end {
        // Moving the rest keeps the travel, so the order of the two buttons doesn't matter.
        End::Rest => (raw, raw + was.full - was.rest),
        End::Full => (was.rest, raw),
    };
    Span::new(motion.source, rest, full).ok_or("Too close to the resting pose: go a bit further")
}

/// `motion` with the bottom (0) or top (1) of the control's travel moved to the measurement `to`.
pub fn with_end(motion: &Motion, end: usize, to: f32) -> Span {
    let [lo, hi] = motion.source.reach();
    motion.span.with_end(motion.source, end, to.clamp(lo, hi))
}

impl Inner {
    fn stats(&self) -> Stats {
        let s = &self.samples;
        let (Some(first), Some(last)) = (s.front(), s.back()) else { return Stats::default() };
        let span = (last.at - first.at).as_secs_f32();
        Stats {
            fps: if span > 0.0 { (s.len() - 1) as f32 / span } else { 0.0 },
            total: Times::of(s.iter().map(|x| x.total)),
            camera: Times::of(s.iter().map(|x| x.camera)),
            tracking: Times::of(s.iter().map(|x| x.tracking)),
            seen: s.iter().filter(|x| x.face).count() as f32 / s.len() as f32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    fn setup(id: u32, source: Source) -> Setup {
        let cc = 101 + id as u8;
        Setup { id, motion: Motion::new(source), target: Continuous::Cc { channel: 1, cc, hires: false }, range: Range::new(0, 127), sends: true }
    }

    fn both() -> [Setup; 2] {
        [setup(1, Source::Mouth), setup(2, Source::HeadTilt)]
    }

    fn session(setups: &[Setup]) -> (Session, Instant) {
        let s = Session::default();
        s.set(setups, true);
        (s, Instant::now())
    }

    /// Plays `n` pictures 33 ms apart, taken with the phone leaning `lean`; what was sent.
    fn play_leaning(s: &Session, from: &mut Instant, n: usize, face: Points, lean: f32) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        for _ in 0..n {
            *from += 33 * MS;
            s.frame(Some(&face), Some(lean), *from, [40 * MS, 10 * MS], |m| out.push(m.to_vec()));
        }
        out
    }

    fn play(s: &Session, from: &mut Instant, n: usize, face: Points) -> Vec<Vec<u8>> {
        play_leaning(s, from, n, face, 0.0)
    }

    fn last(sent: &[Vec<u8>], cc: u8) -> Option<u8> {
        sent.iter().rev().find(|m| m[1] == cc).map(|m| m[2])
    }

    #[test]
    fn the_mouth_moves_its_cc_over_the_whole_range() {
        let (s, mut t) = session(&both());
        assert_eq!(last(&play(&s, &mut t, 60, pretend_face(0.0, 0.0)), 102), Some(0));
        let sent = play(&s, &mut t, 60, pretend_face(0.8, 0.0));
        assert_eq!(last(&sent, 102), Some(127));
        assert!(sent.iter().all(|m| m[..2] == [0xB0, 102]), "the still head sends nothing: {sent:?}");
        assert!(sent.windows(2).all(|w| w[1][2] + 3 > w[0][2]), "upwards, bar a step back: {sent:?}");
    }

    #[test]
    fn a_still_face_goes_quiet() {
        let (s, mut t) = session(&both());
        play(&s, &mut t, 90, pretend_face(0.3, 7.0));
        assert!(play(&s, &mut t, 60, pretend_face(0.3, 7.0)).is_empty());
    }

    #[test]
    fn switched_off_shows_but_sends_nothing_and_on_sends_at_once() {
        let mut set = both();
        set[0].sends = false;
        let (s, mut t) = session(&set);
        let sent = play(&s, &mut t, 60, pretend_face(0.4, 10.0));
        assert!(!sent.is_empty() && sent.iter().all(|m| m[1] == 103));
        assert!(s.view(1).seen && s.view(1).value > Some(0.5));
        set[0].sends = true;
        s.set(&set, true);
        assert!(last(&play(&s, &mut t, 1, pretend_face(0.4, 10.0)), 102).is_some());
    }

    #[test]
    fn it_sends_what_the_control_is_set_to() {
        let mut x = setup(1, Source::Mouth);
        (x.target, x.range) = (Continuous::PitchBend { channel: 4 }, Range::new(16383, 8192));
        let (s, mut t) = session(&[x]);
        assert_eq!(play(&s, &mut t, 60, pretend_face(0.0, 0.0)).last(), Some(&vec![0xE3, 127, 127]));
        assert_eq!(play(&s, &mut t, 60, pretend_face(0.8, 0.0)).last(), Some(&vec![0xE3, 0, 64]));
    }

    #[test]
    fn the_players_own_range() {
        let mut x = setup(1, Source::Mouth);
        assert!(with_pose(&x.motion, End::Rest, None).is_err(), "no face yet");
        x.motion.span = with_pose(&x.motion, End::Rest, Some(0.2)).unwrap();
        assert!(with_pose(&x.motion, End::Full, Some(0.2)).is_err(), "the same pose twice");
        x.motion.span = with_pose(&x.motion, End::Full, Some(0.5)).unwrap();
        let (s, mut t) = session(&[x]);
        assert_eq!(last(&play(&s, &mut t, 90, pretend_face(0.5, 0.0)), 102), Some(127));
        assert_eq!(last(&play(&s, &mut t, 90, pretend_face(0.2, 0.0)), 102), Some(0));
    }

    #[test]
    fn the_phone_leaning_moves_nothing_unless_wanted() {
        let mut x = setup(2, Source::HeadTilt);
        let (s, mut t) = session(&[x]);
        // The phone leans 12 degrees and the head is upright: the picture shows a tilted head.
        assert_eq!(last(&play_leaning(&s, &mut t, 90, pretend_face(0.1, 12.0), 12.0), 103), Some(64));
        x.motion.ignore_phone = false;
        s.set(&[x], true);
        assert!(last(&play_leaning(&s, &mut t, 90, pretend_face(0.1, 12.0), 12.0), 103) > Some(95));
    }

    #[test]
    fn dragging_an_end_changes_what_is_sent() {
        let mut x = setup(1, Source::Mouth);
        let (s, mut t) = session(&[x]);
        assert!(last(&play(&s, &mut t, 90, pretend_face(0.5, 0.0)), 102) < Some(127));
        x.motion.span = with_end(&x.motion, 1, 0.45);
        s.set(&[x], true);
        assert_eq!(last(&play(&s, &mut t, 90, pretend_face(0.5, 0.0)), 102), Some(127));
    }

    #[test]
    fn swapping_moves_only_the_line() {
        let mut x = setup(2, Source::HeadTilt);
        let (s, mut t) = session(&[x]);
        assert_eq!(last(&play(&s, &mut t, 90, pretend_face(0.1, 25.0)), 103), Some(127));
        assert_eq!(s.view(2).raw.map(f32::round), Some(25.0));
        x.motion.swapped = true;
        s.set(&[x], true);
        assert_eq!(last(&play(&s, &mut t, 90, pretend_face(0.1, 25.0)), 103), Some(0));
        assert_eq!(s.view(2).raw.map(f32::round), Some(-25.0));
    }

    #[test]
    fn removed_controls_stop() {
        let (s, mut t) = session(&both());
        s.set(&both()[..1], true);
        let sent = play(&s, &mut t, 60, pretend_face(0.4, 10.0));
        assert!(!sent.is_empty() && sent.iter().all(|m| m[1] == 102));
        assert_eq!(s.view(2), View::default());
    }

    #[test]
    fn times_are_the_middle_and_the_slow_end() {
        let t = Times::of((1..=100).map(|i| i * MS));
        assert!((t.usual_ms - 51.0).abs() < 0.01 && (t.slow_ms - 96.0).abs() < 0.01, "{t:?}");
        assert_eq!(Times::of(std::iter::empty()), Times::default());
    }
}
