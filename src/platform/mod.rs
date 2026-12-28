//! Platform services for OpenRig BT Midi: storage paths, file dialogs, text prompts, tilt
//! motion, window controls, haptics, sharing, URLs, and (on Android) HTTP + PackageInstaller.

use std::path::PathBuf;

pub mod files;
#[cfg(target_os = "android")]
pub mod http;
pub mod motion;
pub mod permission;
pub mod prompt;
pub(crate) mod safe_area;
pub(crate) mod wake;
pub mod window;

#[cfg(target_os = "android")]
pub mod android;

/// Current device battery reading (Android only; `None` on desktop).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

impl Battery {
    /// Decodes `pct | (charging ? 0x100 : 0)` from Android's `OpenRigPlatform.batteryInfo`, or `None` if `< 0`.
    pub fn from_packed(packed: i32) -> Option<Self> {
        if packed < 0 {
            return None;
        }
        Some(Self {
            percent: (packed & 0xFF).min(100) as u8,
            charging: (packed & 0x100) != 0,
        })
    }
}

/// Current battery level and charging state (cached every 10 s on Android; `None` on desktop).
pub fn battery() -> Option<Battery> {
    #[cfg(target_os = "android")]
    {
        android::intents::battery()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

/// A haptic pulse ([`haptic`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Haptic {
    /// A light tick (a key, a pad).
    Tick,
    /// A firmer click (a mode change, a confirmed action).
    Click,
}

/// A haptic pulse; returns at once. Android only (the manifest needs `VIBRATE`); no-op on desktop.
pub fn haptic(h: Haptic) {
    #[cfg(target_os = "android")]
    android::window::haptic(h);
    #[cfg(not(target_os = "android"))]
    let _ = h;
}

/// Shares plain text through Android's share sheet, `subject` as its title. `false` on desktop.
pub fn share_text(subject: &str, text: &str) -> bool {
    #[cfg(target_os = "android")]
    return android::window::share_text(subject, text);
    #[cfg(not(target_os = "android"))]
    {
        let _ = (subject, text);
        false
    }
}

/// Opens `url` in the default browser.
pub fn open_url(url: &str) {
    imp::open_url(url);
}

/// `url` without its path, query and fragment (`https://host`), for logs.
pub fn url_for_log(url: &str) -> &str {
    let after_scheme = url.find("://").map_or(0, |i| i + 3);
    let end = url[after_scheme..].find(['/', '?', '#']).map_or(url.len(), |i| after_scheme + i);
    &url[..end]
}

/// Per-user data directory (`<APPDATA | XDG_DATA_HOME | ~/.local/share>/<dir_name>`).
#[cfg(target_os = "macos")]
pub fn data_dir_for(app_dir_name: &str) -> PathBuf {
    let base = std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join("Library/Application Support"))
        .unwrap_or_else(std::env::temp_dir);
    base.join(app_dir_name)
}

#[cfg(not(target_os = "macos"))]
pub fn data_dir_for(app_dir_name: &str) -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir);
    base.join(app_dir_name)
}

#[cfg(windows)]
mod imp {
    pub fn open_url(url: &str) {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("cmd.exe")
            .args(["/C", "start", "", url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
}

#[cfg(all(not(windows), not(target_os = "android")))]
mod imp {
    #[cfg(target_os = "macos")]
    const OPENER: &str = "open";
    #[cfg(not(target_os = "macos"))]
    const OPENER: &str = "xdg-open";

    pub fn open_url(url: &str) {
        let _ = std::process::Command::new(OPENER).arg(url).spawn();
    }
}

#[cfg(target_os = "android")]
mod imp {
    pub use super::android::intents::open_url;
}
