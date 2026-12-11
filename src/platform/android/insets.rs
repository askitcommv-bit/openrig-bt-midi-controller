//! Edge-to-edge system bar, cutout and keyboard insets for egui on Android.

use super::AndroidApp;
use eframe::egui;
use jni::objects::JClass;
use jni::sys::jint;
use jni::JNIEnv;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::Mutex;

static APP: Mutex<Option<AndroidApp>> = Mutex::new(None);
static KNOWN: AtomicBool = AtomicBool::new(false);
static INSETS: [AtomicI32; 4] = [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)];

pub(crate) fn set_app(app: &AndroidApp) {
    *APP.lock().unwrap_or_else(|e| e.into_inner()) = Some(app.clone());
}

pub(crate) extern "system" fn native_insets<'l>(_env: JNIEnv<'l>, _class: JClass<'l>, l: jint, t: jint, r: jint, b: jint) {
    let _ = std::panic::catch_unwind(|| {
        for (slot, v) in INSETS.iter().zip([l, t, r, b]) {
            slot.store(v.max(0), Ordering::Relaxed);
        }
        KNOWN.store(true, Ordering::Release);
        crate::platform::wake::wake();
    });
}

pub(crate) fn apply(ctx: &egui::Context, raw: &mut egui::RawInput) {
    let Some(screen) = raw.screen_rect else { return };
    let native = raw.viewport().native_pixels_per_point.unwrap_or(1.0);
    let ppp = native * ctx.zoom_factor();
    let free_px = if KNOWN.load(Ordering::Acquire) {
        let [l, t, r, b] = INSETS.each_ref().map(|a| a.load(Ordering::Relaxed));
        let (w, h) = ((screen.max.x * ppp).round() as i32, (screen.max.y * ppp).round() as i32);
        [l, t, w - r, h - b]
    } else {
        let app = APP.lock().unwrap_or_else(|e| e.into_inner());
        let Some(app) = app.as_ref() else { return };
        let r = app.content_rect();
        [r.left, r.top, r.right, r.bottom]
    };
    if let Some(free) = crate::platform::safe_area::content_screen_rect(screen, free_px, ppp) {
        raw.screen_rect = Some(free);
    }
}
