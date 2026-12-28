//! The face control test screen: is the face tracked, what the mouth and head send, and how long
//! that takes. For judging the delay before the full Motion control is built.

use super::{kit, play, screens, App};
use crate::face::{End, Session, Status, Times, View, SOURCES};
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
        Self { session: Session::new(), running: false, asked: false, response: Response::default(), max_fps: 60 }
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
            kit::card(ui, allow);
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
    if source == Source::HeadTilt {
        let mut level = session.edit(i, |c| c.level);
        if kit::switch(ui, &mut level, "Ignore phone tilt", "Only your head counts, however the phone leans") {
            session.edit(i, |c| c.level = level);
        }
        let mut swapped = session.edit(i, |c| c.swapped());
        if kit::switch(ui, &mut swapped, "Swap direction", "The line moves the other way when you tilt") {
            session.edit(i, |c| c.set_swapped(swapped));
        }
    }
    if let Some((end, to)) = meter(ui, i, source, &view, on) {
        session.move_end(i, end, to);
    }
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

/// The movement as the camera sees it, end to end, with a handle where the control's travel begins
/// and one where it ends. Gives the end being dragged and the measurement it's dragged to.
fn meter(ui: &mut Ui, i: usize, source: Source, view: &View, on: bool) -> Option<(usize, f32)> {
    /// Room for the handles' names under the bar.
    const NAMES: f32 = 20.0;
    const GRIP: f32 = 14.0;
    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0 + NAMES), Sense::drag());
    let bar = egui::Rect::from_min_max(row.min, row.max - vec2(48.0, NAMES)).shrink2(vec2(GRIP / 2.0, 0.0));
    let [lo, hi] = source.reach();
    let x = |raw: f32| egui::remap_clamp(raw, lo..=hi, bar.left()..=bar.right());

    // Which end is held, and how far from its middle: it doesn't jump to the finger.
    let held = resp.id.with(("held", i));
    if resp.drag_started() {
        if let Some(at) = ui.input(|i| i.pointer.press_origin()) {
            let end = usize::from((at.x - x(view.ends[1])).abs() < (at.x - x(view.ends[0])).abs());
            ui.data_mut(|d| d.insert_temp(held, (end, x(view.ends[end]) - at.x)));
        }
    }
    let drag = resp.dragged().then(|| ui.data(|d| d.get_temp::<(usize, f32)>(held))).flatten();
    let moved = drag.zip(resp.interact_pointer_pos()).map(|((end, off), at)| (end, egui::remap_clamp(at.x + off, bar.x_range(), lo..=hi)));

    let p = ui.painter();
    let round = CornerRadius::same(8);
    let part = |a: f32, b: f32| egui::Rect::from_x_y_ranges(a.min(b)..=a.max(b), bar.y_range()).shrink2(vec2(0.0, 8.0));
    p.rect_filled(part(bar.left(), bar.right()), round, theme::BG);
    let [bottom, top] = view.ends.map(x);
    p.rect_filled(part(bottom, top), CornerRadius::ZERO, theme::LINE);
    if let Some(raw) = view.raw {
        let now = x(raw);
        let inside = now.clamp(bottom.min(top), bottom.max(top));
        p.rect_filled(part(bottom, inside), CornerRadius::ZERO, if on { theme::CYAN } else { theme::MUTED });
        p.vline(now, part(now, now).y_range(), kit::line(2.0, theme::TEXT));
    }
    for (end, name) in ["min", "max"].into_iter().enumerate() {
        let at = x(view.ends[end]);
        let lit = drag.is_some_and(|d| d.0 == end);
        let grip = egui::Rect::from_center_size(egui::pos2(at, bar.center().y), vec2(GRIP, bar.height()));
        p.rect_filled(grip, CornerRadius::same(6), if lit { theme::CYAN } else { theme::TEXT });
        p.vline(at, grip.shrink(14.0).y_range(), kit::line(2.0, theme::BG));
        let color = if lit { theme::CYAN } else { theme::MUTED };
        p.text(egui::pos2(at, row.bottom()), Align2::CENTER_BOTTOM, name, FontId::proportional(13.5), color);
    }
    let sent = view.midi.map_or("–".into(), |v| v.to_string());
    p.text(egui::pos2(row.right() - 4.0, bar.center().y), Align2::RIGHT_CENTER, sent, FontId::proportional(17.0), theme::TEXT);
    moved
}

fn options(app: &mut App, ui: &mut Ui) {
    ui.label(RichText::new("Response").size(16.0));
    let mut response = app.face.response;
    if kit::segmented(ui, &mut response, &[(Response::Smooth, "Smooth"), (Response::Balanced, "Balanced"), (Response::Fast, "Fast")]) {
        app.face.response = response;
        app.face.session.set_response(response);
    }
    ui.add_space(6.0);
    let mut ahead = app.face.session.ahead();
    if kit::switch(ui, &mut ahead, "Look ahead", "Guesses where a movement is heading, to hide the camera's delay") {
        app.face.session.set_ahead(ahead);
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
