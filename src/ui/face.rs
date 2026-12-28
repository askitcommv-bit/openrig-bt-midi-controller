//! Motion controls on screen: when the camera runs, their settings in the editor (with the live
//! movement and its min and max), the question before the camera is first used, and the card in
//! Settings.

use super::{kit, App, Screen};
use crate::engine::Sight;
use crate::face::{self, End, Session, Setup, Status};
use crate::model::{source_name, Kind, Motion};
use crate::platform::permission;
use crate::theme;
use eframe::egui::{self, vec2, Align2, CornerRadius, FontId, RichText, Sense, Ui};
use openrig_face::{Lost, Response, Source, Span};
use std::time::Duration;

const CAMERA: &str = "android.permission.CAMERA";
/// The screen doesn't need more, and drawing costs the tracker time on a slow phone. What's sent
/// doesn't wait for it.
const REDRAW: Duration = Duration::from_millis(33);

#[derive(Default)]
pub struct FaceState {
    session: Session,
    /// The camera is on, at this many pictures a second at most.
    running: Option<u8>,
    /// The question before the camera is first used is open.
    ask: bool,
}

impl FaceState {
    pub fn asking(&self) -> bool {
        self.ask
    }

    /// For the play bar: how long a movement takes to become MIDI.
    pub fn readout(&self) -> Option<String> {
        self.running?;
        let s = self.session.stats();
        Some(format!("face {:.0} ms ({:.0}/s)", s.total.usual_ms, s.fps))
    }

    fn keep(&mut self, wanted: Option<u8>) {
        if wanted != self.running {
            self.running = wanted;
            match wanted {
                Some(fps) => self.session.start(fps.into()),
                None => self.session.stop(),
            }
        }
    }
}

/// Runs the camera while a motion control needs it (one is on in play mode, or its settings are
/// open), and brings what it sees to the screen. Called every frame.
pub fn tick(app: &mut App, ctx: &egui::Context) {
    let playing = app.screen == Screen::Play;
    let editing = if app.screen == Screen::Edit { app.edit.selected } else { None };
    let mut wanted = false;
    let mut setups = Vec::new();
    for c in app.layouts[app.active].controls() {
        if let Kind::Motion { motion, target, range } = c.kind {
            let sends = playing && app.engine.state(c.id).on;
            wanted |= sends || editing == Some(c.id);
            setups.push(Setup { id: c.id, motion, target, range, sends });
        }
    }
    if wanted && playing && !app.face.ask && !permission::granted(CAMERA) {
        app.face.ask = true;
    }
    let fps = app.settings.face_fps;
    app.face.session.set(&setups, app.settings.face_look_ahead);
    app.face.keep((wanted && app.focused && permission::granted(CAMERA)).then_some(fps));
    for s in &setups {
        let v = app.face.session.view(s.id);
        let watched = app.face.running.is_some() && (s.sends || editing == Some(s.id));
        let sight = match (watched, v.seen) {
            (false, _) => Sight::Asleep,
            (true, false) => Sight::Looking,
            (true, true) => Sight::Tracking,
        };
        let rest = if s.motion.source.centred() { 0.5 } else { 0.0 };
        app.engine.show_motion(s.id, v.value.unwrap_or(rest), &s.range, sight);
    }
    if app.face.running.is_some() {
        ctx.request_repaint_after(REDRAW);
    }
}

/// The question before the camera is first used.
pub fn ask(app: &mut App, ctx: &egui::Context) {
    if !app.face.ask {
        return;
    }
    if permission::granted(CAMERA) {
        app.face.ask = false;
        return;
    }
    let mut no = false;
    egui::Modal::new(egui::Id::new("face-ask")).show(ctx, |ui| {
        ui.set_width(360.0);
        ui.heading("Let the camera follow your face");
        allow(ui);
        no = kit::button(ui, "Not now", kit::Tone::Quiet, true).clicked();
    });
    if no {
        refuse(app);
    }
}

pub fn refuse(app: &mut App) {
    app.face.ask = false;
    app.engine.motion_off(&app.layouts[app.active]);
}

fn allow(ui: &mut Ui) {
    ui.label(RichText::new("It watches your mouth and head through the front camera and turns the movement into MIDI. The picture stays on this phone: it is never saved or sent. The camera is only on while a Motion control is on.").color(theme::MUTED));
    ui.add_space(4.0);
    if kit::button(ui, "Use the camera", kit::Tone::Primary, true).clicked() {
        permission::request(CAMERA);
    }
    if kit::button(ui, "Open Android's settings", kit::Tone::Normal, true).clicked() {
        permission::open_settings();
    }
}

/// Settings › Face control.
pub fn card(app: &mut App, ui: &mut Ui) {
    ui.label(RichText::new("Open your mouth or tilt your head to move a control. Add one in the editor: + Add › Motion (face).").color(theme::MUTED));
    let s = &mut app.settings;
    let mut changed = kit::switch(ui, &mut s.face_look_ahead, "Look ahead", "Guesses where a movement is heading, to hide the camera's delay");
    ui.label(RichText::new("Camera speed").size(16.0));
    changed |= kit::segmented(ui, &mut s.face_fps, &[(30, "30 a second"), (60, "60 if it can")]);
    if changed {
        app.save_settings();
    }
}

/// A motion control's own settings, in the editor.
pub fn settings(app: &mut App, ui: &mut Ui, id: u32, m: &mut Motion) {
    kit::heading(ui, "Follows");
    if kit::segmented(ui, &mut m.source, &[(Source::Mouth, source_name(Source::Mouth)), (Source::HeadTilt, source_name(Source::HeadTilt))]) {
        m.span = Span::usual(m.source);
        m.swapped = false;
    }
    if !permission::granted(CAMERA) {
        kit::card(ui, allow);
        return;
    }
    let view = app.face.session.view(id);
    let (color, text) = match app.face.session.status() {
        Status::Starting => (theme::MUTED, "Starting the camera…".to_string()),
        Status::Tracked => (theme::OK, "I can see your face".to_string()),
        Status::NoFace => (theme::WARN, "No face: look at the front camera".to_string()),
        Status::Failed(why) => (theme::ERR, why),
    };
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(14.0, 22.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 6.0, color);
        ui.label(RichText::new(text).size(15.0));
    });

    kit::heading(ui, "Range");
    if let Some((end, to)) = meter(ui, id, m, view.raw) {
        m.span = face::with_end(m, end, to);
    }
    let names = match m.source {
        Source::Mouth => ["This is closed", "This is open"],
        Source::HeadTilt => ["This is straight", "This is tilted"],
    };
    ui.columns(2, |ui| {
        for (column, (end, name)) in [End::Rest, End::Full].into_iter().zip(names).enumerate() {
            if kit::button(&mut ui[column], name, kit::Tone::Normal, true).clicked() {
                match face::with_pose(m, end, view.raw) {
                    Ok(span) => m.span = span,
                    Err(why) => app.toast(why),
                }
            }
        }
    });
    ui.label(RichText::new("Drag min and max, or hold the pose and tap a button.").color(theme::MUTED));
    kit::switch(ui, &mut m.swapped, "Swap direction", "The line moves the other way");
    if m.source == Source::HeadTilt {
        kit::switch(ui, &mut m.ignore_phone, "Ignore phone tilt", "Only your head counts, however the phone leans");
    }

    kit::heading(ui, "Response");
    kit::segmented(ui, &mut m.response, &[(Response::Smooth, "Smooth"), (Response::Balanced, "Balanced"), (Response::Fast, "Fast")]);
    kit::heading(ui, "If it can't see you");
    kit::segmented(ui, &mut m.lost, &[(Lost::Hold, "Hold"), (Lost::BackToStart, "Back to start")]);
    ui.label(RichText::new("In play mode, tap the control to switch it on or off. It sends only while it's on.").color(theme::MUTED));
}

/// The movement as the camera sees it, end to end, with a handle where the control's travel begins
/// and one where it ends. Gives the end being dragged and the measurement it's dragged to.
fn meter(ui: &mut Ui, id: u32, m: &Motion, raw: Option<f32>) -> Option<(usize, f32)> {
    /// Room for the handles' names under the bar.
    const NAMES: f32 = 20.0;
    const GRIP: f32 = 14.0;
    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0 + NAMES), Sense::drag());
    let bar = egui::Rect::from_min_max(row.min, row.max - vec2(0.0, NAMES)).shrink2(vec2(GRIP / 2.0, 0.0));
    let [lo, hi] = m.source.reach();
    let x = |raw: f32| egui::remap_clamp(raw, lo..=hi, bar.left()..=bar.right());
    let ends = m.span.ends(m.source);

    // Which end is held, and how far from its middle: it doesn't jump to the finger.
    let held = resp.id.with(("held", id));
    if resp.drag_started() {
        if let Some(at) = ui.input(|i| i.pointer.press_origin()) {
            let end = usize::from((at.x - x(ends[1])).abs() < (at.x - x(ends[0])).abs());
            ui.data_mut(|d| d.insert_temp(held, (end, x(ends[end]) - at.x)));
        }
    }
    let drag = resp.dragged().then(|| ui.data(|d| d.get_temp::<(usize, f32)>(held))).flatten();
    let moved = drag.zip(resp.interact_pointer_pos()).map(|((end, off), at)| (end, egui::remap_clamp(at.x + off, bar.x_range(), lo..=hi)));

    let p = ui.painter();
    let round = CornerRadius::same(8);
    let part = |a: f32, b: f32| egui::Rect::from_x_y_ranges(a.min(b)..=a.max(b), bar.y_range()).shrink2(vec2(0.0, 8.0));
    p.rect_filled(part(bar.left(), bar.right()), round, theme::BG);
    let [bottom, top] = ends.map(x);
    p.rect_filled(part(bottom, top), CornerRadius::ZERO, theme::LINE);
    if let Some(raw) = raw {
        let now = x(raw);
        let inside = now.clamp(bottom.min(top), bottom.max(top));
        p.rect_filled(part(bottom, inside), CornerRadius::ZERO, theme::CYAN);
        p.vline(now, part(now, now).y_range(), kit::line(2.0, theme::TEXT));
    }
    for (end, name) in ["min", "max"].into_iter().enumerate() {
        let at = x(ends[end]);
        let lit = drag.is_some_and(|d| d.0 == end);
        let grip = egui::Rect::from_center_size(egui::pos2(at, bar.center().y), vec2(GRIP, bar.height()));
        p.rect_filled(grip, CornerRadius::same(6), if lit { theme::CYAN } else { theme::TEXT });
        p.vline(at, grip.shrink(14.0).y_range(), kit::line(2.0, theme::BG));
        p.text(egui::pos2(at, row.bottom()), Align2::CENTER_BOTTOM, name, FontId::proportional(13.5), if lit { theme::CYAN } else { theme::MUTED });
    }
    moved
}
