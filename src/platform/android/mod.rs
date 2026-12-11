//! Android runtime: NativeActivity startup, JNI helpers, storage paths, crash logging,
//! edge-to-edge safe-area insets, Back button, SAF file dialogs, text prompts, tilt, and
//! in-app APK updates.

pub(crate) mod back;
mod crash;
pub(crate) mod dirs;
pub(crate) mod documents;
pub(crate) mod files;
pub(crate) mod http;
pub(crate) mod insets;
pub(crate) mod installer;
pub(crate) mod intents;
pub(crate) mod jvm;
pub(crate) mod motion;
pub(crate) mod prompt;
pub(crate) mod window;

pub use winit::platform::android::activity::AndroidApp;

use std::path::PathBuf;

/// Initializes Android storage, logging, JNI bridges, BLE activity hook, keep-screen-on, and
/// document provider. Returns the app's data directory.
pub(crate) fn start(app: &AndroidApp) -> PathBuf {
    let java = jvm::get().map(|_| ());
    let dirs = dirs::set_up(app);
    crash::init_logging("OpenRig BT Midi");
    log::info!("OpenRig BT Midi {} starting", crate::build_label());
    let data_dir = super::data_dir_for("openrig-bt-midi");
    crash::install_panic_hook("OpenRig BT Midi".into(), crate::version().into(), data_dir.clone());
    log::info!(
        "data {} (under {}, {}), cache {}",
        data_dir.display(),
        dirs.data_root.display(),
        if dirs.internal_fallback { "internal" } else { "external" },
        dirs.cache.display()
    );
    if let Err(e) = &java {
        log::error!("{e}: Android Java helpers are off");
    }

    let activity = app.activity_as_ptr();
    // SAFETY: android-activity keeps the activity JNI reference valid while the app runs.
    match unsafe { jvm::set_activity(activity) } {
        Ok(true) => {}
        Ok(false) => log::warn!("activity is not {}", jvm::ACTIVITY_CLASS),
        Err(e) => log::warn!("activity: {e}"),
    }
    // SAFETY: as above.
    if let Err(e) = unsafe { crate::ble::peripheral::set_activity(activity) } {
        log::warn!("BLE peripheral activity: {e}");
    }
    app.set_window_flags(
        winit::platform::android::activity::WindowManagerFlags::KEEP_SCREEN_ON,
        winit::platform::android::activity::WindowManagerFlags::empty(),
    );
    insets::set_app(app);
    files::set_cache(&dirs.cache);

    let doc_dir = data_dir.clone();
    let _ = std::thread::Builder::new().name("btmidi-android-start".into()).spawn(move || {
        if java.is_ok() {
            documents::configure(&doc_dir, "OpenRig BT Midi");
        }
        files::purge_old();
        files::opened_ready();
    });

    data_dir
}
