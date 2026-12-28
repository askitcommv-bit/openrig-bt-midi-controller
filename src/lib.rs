//! OpenRig BT MIDI Controller (by askit.fun): a standalone universal Bluetooth LE MIDI
//! controller for phones and tablets, built in the OpenRig visual design language for OpenRig
//! and any standard BLE-MIDI 1.0 host (macOS, iOS, Windows, Linux, DAWs, synths, and hardware
//! adapters).
//!
//! - [`model`]: layouts (pages of controls) and their `.btmidi.json` file format.
//! - [`midi`]: what a control sends, and how host messages light it.
//! - [`engine`]: touches and tilt in, MIDI out, per-control state.
//! - [`face`]: motion controls: mouth and head tilt from the front camera (openrig-face), as MIDI.
//! - [`ble`]: BLE-MIDI 1.0 packet codec, flow-control queue, and Android BLE MIDI peripheral.
//! - [`link`]: high-level Bluetooth connection state, probe and Echo latency tests.
//! - [`store`]: settings and layouts on disk, written atomically in the background.
//! - [`theme`]: OpenRig visual palette, styling, fallback fonts, and vector icons.
//! - [`platform`]: Android runtime (storage, crash log, insets, Back, SAF files, prompts, tilt).
//! - [`updater`]: GitHub release checker and Android PackageInstaller self-updater.
//! - [`ui`]: Play, Edit, Layouts, Templates, Settings, About & Updates screens.

pub mod ble;
pub mod engine;
pub mod face;
pub mod link;
pub mod midi;
pub mod model;
pub mod platform;
pub mod store;
pub mod support;
pub mod templates;
pub mod theme;
pub mod ui;
pub mod updater;

/// The GitHub repository releases (and updates) come from.
pub const UPDATE_REPO: &str = "askitcommv-bit/openrig-bt-midi-controller";

/// The version name (set by the APK builder; crate version otherwise).
pub fn version() -> &'static str {
    option_env!("OPENRIG_ANDROID_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// Optional build number for legacy builds (`0` or unset is omitted).
pub fn build_number() -> Option<&'static str> {
    option_env!("OPENRIG_ANDROID_BUILD").filter(|b| !b.is_empty() && *b != "0")
}

/// The commit the build came from (short hash, `-dirty` when the tree had changes).
pub fn commit() -> Option<&'static str> {
    option_env!("OPENRIG_ANDROID_COMMIT")
}

/// `v0.1.1 · 1a2b3c4`, for About.
pub fn build_label() -> String {
    let mut s = format!("v{}", version());
    if let Some(b) = build_number() {
        s.push_str(&format!(" · build {b}"));
    }
    if let Some(c) = commit() {
        s.push_str(&format!(" · {c}"));
    }
    s
}

/// NativeActivity entry point on Android.
#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: platform::android::AndroidApp) {
    let data_dir = platform::android::start(&app);
    let options = eframe::NativeOptions {
        android_app: Some(app),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    if let Err(e) = eframe::run_native(
        "OpenRig BT MIDI Controller",
        options,
        Box::new(move |cc| Ok(Box::new(ui::App::new(cc, data_dir)))),
    ) {
        log::error!("eframe: {e}");
    }
}
