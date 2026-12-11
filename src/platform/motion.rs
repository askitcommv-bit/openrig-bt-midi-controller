//! Device tilt sensor (game rotation vector, else accelerometer) on Android; unavailable on desktop.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tilt {
    pub pitch: f32,
    pub roll: f32,
    pub nanos: u64,
}

#[allow(dead_code)]
pub fn available() -> bool {
    #[cfg(target_os = "android")]
    return super::android::motion::available();
    #[cfg(not(target_os = "android"))]
    false
}

pub fn start() -> bool {
    #[cfg(target_os = "android")]
    return super::android::motion::start();
    #[cfg(not(target_os = "android"))]
    false
}

pub fn stop() {
    #[cfg(target_os = "android")]
    super::android::motion::stop();
}

pub fn latest() -> Option<Tilt> {
    #[cfg(target_os = "android")]
    return super::android::motion::latest();
    #[cfg(not(target_os = "android"))]
    None
}
