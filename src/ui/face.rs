//! The face control test screen: is the face tracked, what the mouth and head send, and how long
//! that takes. For judging the delay before the full Motion control is built.

use super::{kit, play, screens, App};
use crate::face::{End, Session, Status, Times, SOURCES};
use crate::platform::permission;
use crate::theme;
use eframe::egui::{self, vec2, Align2, CornerRadius, FontId, RichText, Sense, Ui};
use openrig_face::{Response, Source};
use std::time::Duration;

const CAMERA: &str = "android.permission.CAMERA";
/// The numbers don't need more, and drawing costs the tracker time on a slow phone.
const REDRAW: Duration = Duration::from_millis(66);

pub struct FaceState {
    session: Session,
    running: bool,
    asked: bool,
    response: Response,
    max_fps: i32,
}

impl Default for FaceState {
    fn default() -> Self {
        Self { session: Session::new(), running: false, asked: false, response: Response::default(), max_fps: 30 }
    }
}

impl FaceState {
    /// Turns the camera on or off. Called every frame, so it's off on every other screen and in
    /// the background.
    pub fn keep(&mut self, wanted: bool) {
        let want = wanted && permission::granted(CAMERA);
        if want != self.running {
            self.running = want;
            if want {
                self.session.start(self.max_fps);
            } else {
                self.session.stop();
            }
        }
    }
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    if !app.face.running && !app.face.asked && !permission::granted(CAMERA) {
        app.face.asked = true;
        permission::request(CAMERA);
    }
    screens::page(app, ctx, "Face control test", |_, _| {}, |app, ui| {
        if !permission::granted(CAMERA) {
            kit::card(ui, |ui| allow(ui));
            return;
        }
        kit::card(ui, |ui| numbers(app, ui));
        for (i, source) in SOURCES.into_iter().enumerate() {
            ui.add_space(6.0);
            kit::card(ui, |ui| control(app, ui, i, source));
        }
        ui.add_space(6.0);
        kit::card(ui, |ui| options(app, ui));
    });
    ctx.request_repaint_after(REDRAW);
}

fn allow(ui: &mut Ui) {
    ui.label(RichText::new("Face control needs the front camera").size(17.0).strong());
    ui.label(RichText::new("The picture stays on this phone. It is never saved or sent.").color(theme::MUTED));
    ui.add_space(4.0);
    if kit::button(ui, "Allow the camera", kit::Tone::Primary, true).clicked() {
        permission::request(CAMERA);
    }
    if kit::button(ui, "Open Android's settings", kit::Tone::Normal, true).clicked() {
        permission::open_settings();
    }
}

fn dot(ui: &mut Ui, color: egui::Color32, text: &str) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(14.0, 22.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 6.0, color);
        ui.label(RichText::new(text).size(16.0));
    });
}

fn numbers(app: &mut App, ui: &mut Ui) {
    let (color, text) = match app.face.session.status() {
        Status::Starting => (theme::MUTED, "Starting the camera…".to_string()),
        Status::Tracked => (theme::OK, "Face tracked".to_string()),
        Status::NoFace => (theme::WARN, "No face: look at the front camera".to_string()),
        Status::Failed(why) => (theme::ERR, why),
    };
    dot(ui, color, &text);
    let (color, text) = play::status_text(app);
    dot(ui, color, &text);

    let s = app.face.session.stats();
    ui.add_space(6.0);
    ui.columns(2, |ui| {
        big(&mut ui[0], &format!("{:.0} ms", s.total.usual_ms), "camera to Bluetooth");
        big(&mut ui[1], &format!("{:.0}", s.fps), "pictures a second");
    });
    let detail = |name: &str, t: Times| format!("{name} {:.0} ms (slowest {:.0})", t.usual_ms, t.slow_ms);
    ui.label(
        RichText::new(format!("{}  ·  {}  ·  {}  ·  face in {:.0}%", detail("Total", s.total), detail("Camera", s.camera), detail("Tracking", s.tracking), s.seen * 100.0))
            .size(13.5)
            .color(theme::MUTED),
    );
    ui.label(RichText::new("Bluetooth's own trip, the tablet's sound and the smoothing come on top: judge those by ear.").size(13.5).color(theme::MUTED));
}

fn big(ui: &mut Ui, number: &str, what: &str) {
    ui.label(RichText::new(number).size(40.0).strong());
    ui.label(RichText::new(what).size(14.0).color(theme::MUTED));
}

fn control(app: &mut App, ui: &mut Ui, i: usize, source: Source) {
    let (name, rest, full) = match source {
        Source::Mouth => ("Mouth open", "This is closed", "This is wide open"),
        Source::HeadTilt => ("Head tilt", "This is straight", "This is tilted"),
    };
    let session = app.face.session.clone();
    let view = session.view(i);
    let (mut on, mut cc, mut channel) = session.edit(i, |c| (c.on, c.cc, c.channel));
    if kit::switch(ui, &mut on, name, "") {
        session.edit(i, |c| c.on = on);
    }
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let rect = row.with_max_x(row.right() - 48.0);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(10), theme::BG);
    if let Some(v) = view.value {
        // The head rests in the middle and goes both ways.
        let from = if source.centred() { 0.5 } else { 0.0 };
        let x = |v: f32| rect.left() + rect.width() * v;
        let bar = egui::Rect::from_x_y_ranges(x(v.min(from))..=x(v.max(from)), rect.y_range());
        p.rect_filled(bar, CornerRadius::same(10), if on { theme::CYAN } else { theme::LINE });
    }
    let sent = view.midi.map_or("–".into(), |v| v.to_string());
    p.text(row.right_center() - vec2(4.0, 0.0), Align2::RIGHT_CENTER, sent, FontId::proportional(17.0), theme::TEXT);
    ui.add_space(4.0);
    let mut message = None;
    ui.columns(2, |ui| {
        for (column, (end, label)) in [(End::Rest, rest), (End::Full, full)].into_iter().enumerate() {
            if kit::button(&mut ui[column], label, kit::Tone::Normal, true).clicked() {
                message = Some(session.set_end(i, end).err().unwrap_or("Range set"));
            }
        }
    });
    if let Some(m) = message {
        app.toast(m);
    }
    kit::row(ui, "Sends CC", |ui| {
        if kit::stepper_u8(ui, ("face-cc", i), &mut cc, 0, 119, |v| v.to_string()) {
            session.edit(i, |c| c.cc = cc);
        }
    });
    kit::row(ui, "Channel", |ui| {
        if kit::stepper_u8(ui, ("face-ch", i), &mut channel, 1, 16, |v| v.to_string()) {
            session.edit(i, |c| c.channel = channel);
        }
    });
}

fn options(app: &mut App, ui: &mut Ui) {
    ui.label(RichText::new("Response").size(16.0));
    let mut response = app.face.response;
    if kit::segmented(ui, &mut response, &[(Response::Smooth, "Smooth"), (Response::Balanced, "Balanced"), (Response::Fast, "Fast")]) {
        app.face.response = response;
        app.face.session.set_response(response);
    }
    ui.add_space(6.0);
    ui.label(RichText::new("Camera speed").size(16.0));
    let mut fps = app.face.max_fps;
    if kit::segmented(ui, &mut fps, &[(30, "30 a second"), (60, "60 if it can")]) {
        app.face.max_fps = fps;
        app.face.keep(false);
    }
    ui.label(RichText::new("Learning a control in OpenRig? Switch the other movement off first, so only one sends.").size(13.5).color(theme::MUTED));
}
