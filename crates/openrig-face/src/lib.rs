//! Face movements as control values: how far the mouth is open, how far the head is tilted.
//!
//! [`Yuv`] camera picture → [`Tracker`] (478 face points, MediaPipe's numbering) → [`Points`] →
//! [`Source::measure`] (raw, independent of distance to the camera) → [`Follower`] (smoothing, the
//! player's [`Span`], and what happens when the face is lost). [`Level`] takes the phone's own lean
//! out of the head's tilt.
//!
//! All of that is plain Rust, the same on every device. The feature `litert` adds what runs the
//! models and, on Android, the front camera. Pictures are used in memory and dropped: nothing here
//! saves or sends them.

mod ahead;
#[cfg(all(target_os = "android", feature = "litert"))]
pub mod camera;
mod follow;
mod image;
mod level;
#[cfg(feature = "litert")]
pub mod litert;
mod measure;
mod smooth;
mod track;

pub use ahead::Ahead;
pub use follow::{Follower, Lost, Output, Span};
pub use image::{Outside, Square, Yuv};
pub use level::Level;
pub use measure::{Points, Source};
pub use smooth::{OneEuro, Response};
pub use track::{Face, Models, Tracker};
