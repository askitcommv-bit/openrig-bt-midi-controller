//! Looks a little ahead while the player moves, to make up for the time a picture needs to become a
//! value. A still face is left to the smoothing; a moving one follows the line through its last
//! few pictures.

/// Pictures the line goes through.
const PICTURES: usize = 4;
/// Older than this, a picture says nothing about the movement now.
const RECENT_S: f64 = 0.12;
/// Travel per second where looking ahead begins, and where it's fully on.
const SPEEDS: [f32; 2] = [0.5, 1.6];
/// The most a guess may leave the last measurement behind, of the whole travel.
const MOST: f32 = 0.16;

#[derive(Debug, Clone, Default)]
pub struct Ahead {
    last: [Option<(f64, f32)>; PICTURES],
}

impl Ahead {
    pub fn reset(&mut self) {
        self.last = Default::default();
    }

    /// Where `x`, seen at `t` seconds, is heading `ahead` seconds later, and how much to go by
    /// that (0 a still face, 1 a clear movement).
    pub fn next(&mut self, x: f32, t: f64, ahead: f32) -> (f32, f32) {
        self.last.rotate_right(1);
        self.last[0] = Some((t, x));
        let recent = || self.last.iter().flatten().filter(|p| t - p.0 < RECENT_S).map(|p| ((p.0 - t) as f32, p.1));
        let n = recent().count();
        if n < 3 {
            return (x, 0.0);
        }
        let n = n as f32;
        let (mt, mx) = recent().fold((0.0, 0.0), |s, p| (s.0 + p.0 / n, s.1 + p.1 / n));
        let (up, down) = recent().fold((0.0, 0.0), |s, p| (s.0 + (p.0 - mt) * (p.1 - mx), s.1 + (p.0 - mt).powi(2)));
        if down <= 0.0 {
            return (x, 0.0);
        }
        let slope = up / down;
        let k = ((slope.abs() - SPEEDS[0]) / (SPEEDS[1] - SPEEDS[0])).clamp(0.0, 1.0);
        // From the newest picture on. A last step slower than the line means the movement is
        // slowing down, and goes on doing so: it's about to stop, and must not be carried past that.
        let newest = self.last[1].map_or(slope, |(before, was)| (x - was) / ((t - before) as f32).max(1e-3));
        let way = slope.signum();
        let speed = way * (slope * way).min((2.0 * newest - slope) * way).max(0.0);
        let guess = x + (speed * ahead).clamp(-MOST, MOST);
        (guess, k * k * (3.0 - 2.0 * k))
    }
}
