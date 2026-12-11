//! Orientation lock, immersive mode and keep-screen-on on Android; no-op on desktop.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    #[allow(dead_code)]
    Any,
    Landscape,
    Portrait,
}

pub fn set_orientation(o: Orientation) {
    #[cfg(target_os = "android")]
    super::android::window::set_orientation(o);
    #[cfg(not(target_os = "android"))]
    let _ = o;
}

pub fn set_immersive(on: bool) {
    #[cfg(target_os = "android")]
    super::android::window::set_immersive(on);
    #[cfg(not(target_os = "android"))]
    let _ = on;
}

pub fn set_keep_screen_on(on: bool) {
    #[cfg(target_os = "android")]
    super::android::window::set_keep_screen_on(on);
    #[cfg(not(target_os = "android"))]
    let _ = on;
}
