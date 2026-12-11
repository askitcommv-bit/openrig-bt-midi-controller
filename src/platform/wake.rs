//! Wakes the UI when something finishes off the UI thread (a file dialog answer, Back, tilt).

use eframe::egui;
use std::sync::Mutex;

static CTX: Mutex<Option<egui::Context>> = Mutex::new(None);

pub(crate) fn set(ctx: &egui::Context) {
    *CTX.lock().unwrap_or_else(|e| e.into_inner()) = Some(ctx.clone());
}

pub(crate) fn wake() {
    let ctx = CTX.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(ctx) = ctx {
        ctx.request_repaint();
    }
}
