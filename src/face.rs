//! Face control, the test build's part: mouth and head tilt from the front camera as two CCs, with
//! how long each picture took to become MIDI.
//!
//! [`Session::frame`] runs on the camera thread and sends straight from there, so the screen's own
//! drawing never holds a value up. The desktop preview plays a made-up face.

use openrig_face::{Follower, Points, Response, Source, Span};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub const SOURCES: [Source; 2] = [Source::Mouth, Source::HeadTilt];
/// How far back the numbers on screen look.
const WINDOW: Duration = Duration::from_secs(3);
/// No picture for this long: the camera hasn't started, or has stopped.
const STALLED: Duration = Duration::from_secs(1);
/// The furthest a movement is guessed ahead: further, and stops overshoot.
const MOST_AHEAD: Duration = Duration::from_millis(45);

/// One movement and the CC it sends.
#[derive(Debug, Clone)]
pub struct Control {
    pub on: bool,
    pub channel: u8,
    pub cc: u8,
    /// Head tilt: only the head counts, not how the phone leans.
    pub level: bool,
    follower: Follower,
    /// The newest measurement, before range and smoothing (what "set" buttons take).
    raw: Option<f32>,
    value: Option<f32>,
    sent: Option<u8>,
}

impl Control {
    fn new(source: Source, cc: u8) -> Self {
        // Ranges that suit most faces until the player sets their own.
        let (rest, full) = match source {
            Source::Mouth => (0.05, 0.6),
            Source::HeadTilt => (0.0, 20.0),
        };
        let span = Span { rest, full };
        Self { on: true, channel: 1, cc, level: source == Source::HeadTilt, follower: Follower::new(source, span), raw: None, value: None, sent: None }
    }

    /// The movement goes the other way through its range.
    pub fn swapped(&self) -> bool {
        self.follower.swapped
    }

    pub fn set_swapped(&mut self, on: bool) {
        self.follower.swapped = on;
    }

    /// Follows one picture. The CC message, when the value moved.
    fn frame(&mut self, points: Option<&Points>, lean: Option<f32>, t: f64) -> Option<[u8; 3]> {
        let levelled = points.zip(lean).filter(|_| self.level).map(|(p, lean)| p.turned(-lean));
        let points = levelled.as_ref().or(points);
        self.raw = points.and_then(|p| self.follower.measure(p));
        self.value = self.follower.frame(points, t).map(|o| o.value);
        let at = self.value? * 127.0;
        // Past half a step and a little: a still face between two steps doesn't flicker.
        let moved = self.sent.is_none_or(|s| (at - f32::from(s)).abs() > 0.6);
        if !self.on || !moved {
            return None;
        }
        let v = at.round() as u8;
        self.sent = Some(v);
        Some([0xB0 | (self.channel.clamp(1, 16) - 1), self.cc.min(127), v])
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
    /// Head tilt as the picture shows it, the phone's lean, and the first without the second.
    tilts: Option<[f32; 3]>,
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

/// The numbers for the screen and the log.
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

/// What the screen shows of one control.
#[derive(Debug, Clone, Copy)]
pub struct View {
    /// What the camera measures now, before range and smoothing.
    pub raw: Option<f32>,
    /// The measurements at the bottom and top of the control's travel.
    pub ends: [f32; 2],
    pub midi: Option<u8>,
}

struct Inner {
    controls: [Control; 2],
    samples: VecDeque<Sample>,
    /// Guess where a movement is heading, to hide the camera's delay.
    ahead: bool,
    failed: Option<String>,
    start: Instant,
    logged: Instant,
}

#[derive(Clone)]
pub struct Session(Arc<Mutex<Inner>>);

impl Session {
    pub fn new() -> Self {
        let now = Instant::now();
        // CC 102 and 103: undefined in the MIDI spec and in OpenRig's default maps (20 to 23 change
        // presets there), so nothing reacts until it's assigned.
        let controls = [Control::new(SOURCES[0], 102), Control::new(SOURCES[1], 103)];
        Session(Arc::new(Mutex::new(Inner { controls, samples: VecDeque::new(), ahead: true, failed: None, start: now, logged: now })))
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Takes one picture's result and sends what moved. `lean`: the phone's own, when it was taken;
    /// `taken`: when the sensor started on it.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(&self, points: Option<&Points>, lean: Option<f32>, taken: Instant, camera: Duration, tracking: Duration, mut send: impl FnMut(&[u8])) {
        let mut s = self.lock();
        let t = taken.saturating_duration_since(s.start).as_secs_f64();
        let ahead = if s.ahead { (camera + tracking).min(MOST_AHEAD).as_secs_f32() } else { 0.0 };
        for c in &mut s.controls {
            c.follower.ahead = ahead;
            if let Some(msg) = c.frame(points, lean, t) {
                send(&msg);
            }
        }
        let tilts = points.zip(lean).and_then(|(p, lean)| {
            Some([Source::HeadTilt.measure(p)?, lean, Source::HeadTilt.measure(&p.turned(-lean))?])
        });
        let now = Instant::now();
        s.failed = None;
        s.samples.push_back(Sample { at: now, camera, tracking, total: now.saturating_duration_since(taken), face: points.is_some(), tilts });
        while s.samples.front().is_some_and(|f| now - f.at > WINDOW) {
            s.samples.pop_front();
        }
        if now - s.logged >= WINDOW {
            s.logged = now;
            log::info!("face {:?}", s.stats());
            let mut spread = [[f32::MAX, f32::MIN]; 3];
            for tilts in s.samples.iter().filter_map(|x| x.tilts) {
                for (r, v) in spread.iter_mut().zip(tilts) {
                    *r = [r[0].min(v), r[1].max(v)];
                }
            }
            if spread[0][0] <= spread[0][1] {
                log::info!("face tilt: picture {:.1?}, phone {:.1?}, head {:.1?}", spread[0], spread[1], spread[2]);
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

    pub fn view(&self, i: usize) -> View {
        let c = &self.lock().controls[i];
        View { raw: c.raw, ends: c.follower.span.ends(c.follower.source), midi: c.sent }
    }

    /// A control's settings, changed in place.
    pub fn edit<R>(&self, i: usize, change: impl FnOnce(&mut Control) -> R) -> R {
        change(&mut self.lock().controls[i])
    }

    pub fn ahead(&self) -> bool {
        self.lock().ahead
    }

    pub fn set_ahead(&self, on: bool) {
        self.lock().ahead = on;
    }

    pub fn set_response(&self, r: Response) {
        for c in &mut self.lock().controls {
            c.follower.response = r;
        }
    }

    /// Moves the bottom (0) or top (1) of the control's travel to the measurement `to`.
    pub fn move_end(&self, i: usize, end: usize, to: f32) {
        let f = &mut self.lock().controls[i].follower;
        let [lo, hi] = f.source.reach();
        f.span = f.span.with_end(f.source, end, to.clamp(lo, hi));
    }

    /// Takes the pose held right now as one end of the control's range.
    pub fn set_end(&self, i: usize, end: End) -> Result<(), &'static str> {
        let mut s = self.lock();
        let c = &mut s.controls[i];
        let raw = c.raw.ok_or("No face right now: look at the camera and try again")?;
        let source = c.follower.source;
        let was = c.follower.span;
        let wanted = match end {
            // Moving the rest keeps the travel, so the order of the two buttons doesn't matter.
            End::Rest => (raw, raw + was.full - was.rest),
            End::Full => (was.rest, raw),
        };
        c.follower.span = Span::new(source, wanted.0, wanted.1).ok_or("Too close to the resting pose: go a bit further")?;
        Ok(())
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
                Event::Frame(f) => me.frame(f.points.as_ref(), f.lean, f.taken, f.camera, f.tracking, |msg| crate::link::send_now(msg, true)),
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
                let (camera, tracking) = (Duration::from_millis(38), Duration::from_millis(12));
                let taken = Instant::now().checked_sub(camera + tracking).unwrap_or_else(Instant::now);
                me.frame(Some(&face), Some(0.0), taken, camera, tracking, |_| {});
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

    /// Plays `n` pictures 33 ms apart; what was sent.
    fn play(s: &Session, from: &mut Instant, n: usize, face: Option<Points>) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        for _ in 0..n {
            *from += 33 * MS;
            s.frame(face.as_ref(), None, *from, 40 * MS, 10 * MS, |m| out.push(m.to_vec()));
        }
        out
    }

    #[test]
    fn the_mouth_moves_its_cc_over_the_whole_range() {
        let (s, mut t) = (Session::new(), Instant::now());
        play(&s, &mut t, 60, Some(pretend_face(0.0, 0.0)));
        assert_eq!(s.view(0).midi, Some(0));
        let sent = play(&s, &mut t, 60, Some(pretend_face(0.8, 0.0)));
        assert_eq!(s.view(0).midi, Some(127));
        assert!(sent.iter().all(|m| m[..2] == [0xB0, 102]), "the still head sends nothing: {sent:?}");
        assert!(sent.windows(2).all(|w| w[1][2] + 3 > w[0][2]), "upwards, bar a step back: {sent:?}");
    }

    #[test]
    fn a_still_face_goes_quiet() {
        let (s, mut t) = (Session::new(), Instant::now());
        play(&s, &mut t, 90, Some(pretend_face(0.3, 7.0)));
        assert!(play(&s, &mut t, 60, Some(pretend_face(0.3, 7.0))).is_empty());
    }

    #[test]
    fn switched_off_sends_nothing() {
        let (s, mut t) = (Session::new(), Instant::now());
        s.edit(0, |c| c.on = false);
        let sent = play(&s, &mut t, 30, Some(pretend_face(0.4, 10.0)));
        assert!(!sent.is_empty() && sent.iter().all(|m| m[1] == 103));
    }

    #[test]
    fn the_players_own_range() {
        let (s, mut t) = (Session::new(), Instant::now());
        assert!(s.set_end(0, End::Rest).is_err(), "no face yet");
        play(&s, &mut t, 2, Some(pretend_face(0.2, 0.0)));
        s.set_end(0, End::Rest).unwrap();
        assert!(s.set_end(0, End::Full).is_err(), "the same pose twice");
        play(&s, &mut t, 2, Some(pretend_face(0.5, 0.0)));
        s.set_end(0, End::Full).unwrap();
        play(&s, &mut t, 90, Some(pretend_face(0.5, 0.0)));
        assert_eq!(s.view(0).midi, Some(127));
        play(&s, &mut t, 90, Some(pretend_face(0.2, 0.0)));
        assert_eq!(s.view(0).midi, Some(0));
    }

    #[test]
    fn the_phone_leaning_moves_nothing_unless_wanted() {
        let (s, mut t) = (Session::new(), Instant::now());
        // The phone leans 12 degrees and the head is upright: the picture shows a tilted head.
        let mut lean = |s: &Session| {
            for _ in 0..90 {
                t += 33 * MS;
                s.frame(Some(&pretend_face(0.1, 12.0)), Some(12.0), t, 40 * MS, 10 * MS, |_| {});
            }
            s.view(1).midi
        };
        assert_eq!(lean(&s), Some(64));
        s.edit(1, |c| c.level = false);
        assert!(lean(&s) > Some(95));
    }

    #[test]
    fn dragging_an_end_changes_what_is_sent() {
        let (s, mut t) = (Session::new(), Instant::now());
        play(&s, &mut t, 90, Some(pretend_face(0.5, 0.0)));
        assert!(s.view(0).midi < Some(127));
        s.move_end(0, 1, 0.45);
        play(&s, &mut t, 90, Some(pretend_face(0.5, 0.0)));
        assert_eq!((s.view(0).midi, s.view(0).ends), (Some(127), [0.05, 0.45]));
    }

    #[test]
    fn swapping_turns_the_values_around() {
        let (s, mut t) = (Session::new(), Instant::now());
        play(&s, &mut t, 90, Some(pretend_face(0.1, 25.0)));
        let line = |s: &Session| s.view(1).raw.map(f32::round);
        assert_eq!((s.view(1).midi, line(&s), s.view(1).ends), (Some(127), Some(25.0), [-20.0, 20.0]));
        s.edit(1, |c| c.set_swapped(true));
        play(&s, &mut t, 90, Some(pretend_face(0.1, 25.0)));
        assert_eq!((s.view(1).midi, line(&s), s.view(1).ends), (Some(0), Some(-25.0), [-20.0, 20.0]), "only the line moves");
    }

    #[test]
    fn times_are_the_middle_and_the_slow_end() {
        let t = Times::of((1..=100).map(|i| i * MS));
        assert!((t.usual_ms - 51.0).abs() < 0.01 && (t.slow_ms - 96.0).abs() < 0.01, "{t:?}");
        assert_eq!(Times::of(std::iter::empty()), Times::default());
    }
}
