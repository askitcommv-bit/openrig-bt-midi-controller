//! Android's runtime permissions, by name (`android.permission.CAMERA`), for what the app needs
//! beyond Bluetooth (`ble::peripheral` asks for that). Desktop: always granted.

/// The user allowed it.
pub fn granted(permission: &str) -> bool {
    #[cfg(target_os = "android")]
    return super::android::intents::permission_granted(permission);
    #[cfg(not(target_os = "android"))]
    {
        let _ = permission;
        true
    }
}

/// Shows Android's prompt and returns at once; ask [`granted`] for the answer. After two refusals
/// Android shows nothing any more: offer [`open_settings`] next to it.
pub fn request(permission: &str) {
    #[cfg(target_os = "android")]
    if let Err(e) = super::android::intents::request_permission(permission) {
        log::warn!("{permission}: {e}");
    }
    #[cfg(not(target_os = "android"))]
    let _ = permission;
}

/// Android's own page with this app's permissions.
pub fn open_settings() {
    #[cfg(target_os = "android")]
    if let Err(e) = super::android::intents::open_app_settings() {
        log::warn!("app settings: {e}");
    }
}
