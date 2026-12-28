//! The app: screens, the frame loop, and what ties the layout, the engine and the Bluetooth link
//! together.

mod about;
mod draw;
mod edit;
mod face;
mod kit;
mod play;
mod screens;

use crate::engine::{Engine, Out};
use crate::link::Link;
use crate::model::{BackupFile, ImportedFile, Layout, LayoutFile, Orientation};
use crate::platform::files::{self, FileKind, FileOutcome, FileRequest};
use crate::platform::{self, motion, prompt, window};
use crate::store::{Settings, Store};
use crate::support::Support;
use crate::theme;
use crate::updater::Updater;
use eframe::egui;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub use edit::EditState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Play,
    Edit,
    Layouts,
    Templates,
    Settings,
    /// The face control test.
    Face,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoreAsk {
    Updates,
    About,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    ControlLabel(u32),
    PageName(usize),
    RenameLayout(String),
    DeviceName,
}

impl Ask {
    fn tag(&self) -> String {
        match self {
            Ask::ControlLabel(id) => format!("label:{id}"),
            Ask::PageName(i) => format!("page:{i}"),
            Ask::RenameLayout(id) => format!("rename:{id}"),
            Ask::DeviceName => "device-name".into(),
        }
    }

    fn from_tag(tag: &str) -> Option<Ask> {
        if let Some(n) = tag.strip_prefix("label:") {
            n.parse().ok().map(Ask::ControlLabel)
        } else if let Some(n) = tag.strip_prefix("page:") {
            n.parse().ok().map(Ask::PageName)
        } else if tag == "device-name" {
            Some(Ask::DeviceName)
        } else {
            tag.strip_prefix("rename:").map(|s| Ask::RenameLayout(s.to_string()))
        }
    }
}

struct InlineAsk {
    ask: Ask,
    title: String,
    text: String,
}

pub struct App {
    store: Store,
    settings: Settings,
    layouts: Vec<Layout>,
    active: usize,
    engine: Engine,
    link: Link,
    page: usize,
    screen: Screen,
    edit: EditState,
    play: play::PlayState,
    face: face::FaceState,
    core_ask: Option<CoreAsk>,
    update_label: Option<String>,
    updater: Updater,
    support: Support,
    export_json: Option<String>,
    toast: Option<(String, Instant)>,
    inline_ask: Option<InlineAsk>,
    confirm_delete: Option<String>,
    applied: Applied,
    tilt_on: bool,
    tilt_seen: u64,
    layout_dirty: Option<Instant>,
    focused: bool,
    settle: Option<Instant>,
}

#[derive(Default, PartialEq)]
struct Applied {
    orientation: Option<Orientation>,
    play_mode: Option<bool>,
    awake: Option<bool>,
}

fn waker(ctx: &egui::Context) -> impl Fn() + Send + Sync + 'static {
    let ctx = ctx.clone();
    move || ctx.request_repaint()
}

pub const ICON_RGBA: &[u8] = include_bytes!("../../android/icon-128.rgba");

pub fn window_icon() -> egui::IconData {
    egui::IconData { rgba: ICON_RGBA.to_vec(), width: 128, height: 128 }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(notice) = self.updater.poll() {
            self.toast(notice);
        }
        #[cfg(target_os = "android")]
        if crate::platform::android::back::take() {
            if self.updater.open {
                self.updater.open = false;
            } else if self.support.open {
                self.support.close_modal();
            } else if self.inline_ask.is_some() || self.confirm_delete.is_some() {
                self.back();
            } else if self.screen == Screen::Play && play::dismiss_card(self) {
                // Connect overlay dismissed.
            } else if self.screen != Screen::Play {
                self.back();
            } else {
                crate::platform::android::back::to_background();
            }
        }

        self.update_label = self.updater.status_bar_label();
        self.frame(ctx);
        match self.core_ask.take() {
            Some(CoreAsk::Updates) => self.updater.open_window(),
            Some(CoreAsk::About) => self.support.open_modal(),
            None => {}
        }
        about::show_updater(ctx, &mut self.updater);
        about::show_about(ctx, &mut self.support);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let outs = self.engine.release_all(&self.layouts[self.active], Instant::now());
        self.run(outs);
        if self.layout_dirty.take().is_some() {
            self.store.save_layout(&self.layouts[self.active]);
        }
        self.store.flush(Duration::from_millis(400));
    }

    #[cfg(target_os = "android")]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        crate::platform::android::insets::apply(ctx, raw_input);
    }

    #[cfg(target_os = "android")]
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::BG.to_normalized_gamma_f32()
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, data_dir: PathBuf) -> Self {
        let ctx = cc.egui_ctx.clone();
        platform::wake::set(&ctx);
        kit::style(&ctx);
        let support = Support::open(&data_dir);
        let (store, mut settings, mut layouts) = Store::open(data_dir);
        if layouts.is_empty() {
            for t in crate::templates::ALL.iter().take(3) {
                layouts.push((t.build)());
            }
            for l in &layouts {
                store.save_layout(l);
            }
            settings.active = layouts[0].id.clone();
        }
        let active = layouts.iter().position(|l| l.id == settings.active).unwrap_or(0);
        settings.active = layouts[active].id.clone();
        settings.order = layouts.iter().map(|l| l.id.clone()).collect();
        store.save_settings(&settings);
        let engine = Engine::new(&layouts[active]);
        let link = Link::start(waker(&ctx), settings.low_latency);
        let mut updater = Updater::new();
        if Updater::supported() {
            updater.start_check(true);
        }
        App {
            store,
            settings,
            layouts,
            active,
            engine,
            link,
            page: 0,
            screen: Screen::Play,
            edit: EditState::default(),
            play: play::PlayState::default(),
            face: face::FaceState::default(),
            core_ask: None,
            update_label: None,
            updater,
            support,
            export_json: None,
            toast: None,
            inline_ask: None,
            confirm_delete: None,
            applied: Applied::default(),
            tilt_on: false,
            tilt_seen: 0,
            layout_dirty: None,
            focused: true,
            settle: None,
        }
    }

    pub(super) fn modal_open(&self) -> bool {
        self.updater.open || self.support.open || self.inline_ask.is_some() || self.confirm_delete.is_some()
    }

    fn layout(&self) -> &Layout {
        &self.layouts[self.active]
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
    }

    fn run(&mut self, outs: Vec<Out>) {
        let mut buzz = false;
        for o in outs {
            match o {
                Out::Send { msg, coalesce } => self.link.send(&msg, coalesce),
                Out::Haptic => buzz = true,
                Out::Page(p) => self.set_page(p),
            }
        }
        if buzz && self.settings.haptics {
            platform::haptic(platform::Haptic::Tick);
        }
    }

    fn set_page(&mut self, p: usize) {
        let p = p.min(self.layout().pages.len().saturating_sub(1));
        if p != self.page {
            let now = Instant::now();
            let outs = self.engine.release_all(&self.layouts[self.active], now);
            self.run(outs);
            self.page = p;
        }
    }

    fn activate(&mut self, i: usize) {
        let now = Instant::now();
        let outs = self.engine.release_all(&self.layouts[self.active], now);
        self.run(outs);
        self.active = i.min(self.layouts.len() - 1);
        self.page = 0;
        self.engine.reset(&self.layouts[self.active]);
        self.edit = EditState::default();
        self.settings.active = self.layouts[self.active].id.clone();
        self.store.save_settings(&self.settings);
    }

    fn layout_changed(&mut self) {
        self.engine.sync(&self.layouts[self.active]);
        self.page = self.page.min(self.layout().pages.len() - 1);
        self.layout_dirty.get_or_insert_with(Instant::now);
    }

    fn save_settings(&mut self) {
        self.settings.order = self.layouts.iter().map(|l| l.id.clone()).collect();
        self.store.save_settings(&self.settings);
    }

    fn add_layout(&mut self, mut l: Layout, go_edit: bool) {
        l.id = crate::model::new_layout_id();
        l.name = self.unique_name(&l.name);
        self.store.save_layout(&l);
        self.layouts.push(l);
        let i = self.layouts.len() - 1;
        self.activate(i);
        self.save_settings();
        self.screen = if go_edit { Screen::Edit } else { Screen::Play };
    }

    fn unique_name(&self, base: &str) -> String {
        let base = base.trim();
        if !self.layouts.iter().any(|l| l.name == base) {
            return base.to_string();
        }
        (2..).map(|n| format!("{base} {n}")).find(|n| !self.layouts.iter().any(|l| &l.name == n)).unwrap_or_default()
    }

    fn import_path(&mut self, path: &Path) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match std::fs::read(path) {
            Ok(bytes) => self.import_bytes(&name, &bytes),
            Err(e) => self.toast(format!("Couldn't read {name}: {e}")),
        }
    }

    fn import_bytes(&mut self, name: &str, bytes: &[u8]) {
        match std::str::from_utf8(bytes)
            .map_err(|_| "Not a text file".to_string())
            .and_then(LayoutFile::parse_any)
        {
            Ok(ImportedFile::Single(l)) => {
                let shown = l.name.clone();
                self.add_layout(l, false);
                self.toast(format!("Imported \"{shown}\""));
            }
            Ok(ImportedFile::Backup { layouts, active_id }) => {
                let mut added = 0usize;
                let mut skipped = 0usize;
                let mut activate_idx: Option<usize> = None;
                for mut l in layouts {
                    let orig_id = l.id.clone();
                    let identical = self.layouts.iter().position(|e| {
                        e.name == l.name
                            && e.orientation == l.orientation
                            && e.grid == l.grid
                            && e.pages == l.pages
                    });
                    if let Some(idx) = identical {
                        skipped += 1;
                        if active_id.as_deref() == Some(orig_id.as_str()) {
                            activate_idx = Some(idx);
                        }
                        continue;
                    }
                    l.id = crate::model::new_layout_id();
                    l.name = self.unique_name(&l.name);
                    self.store.save_layout(&l);
                    self.layouts.push(l);
                    let idx = self.layouts.len() - 1;
                    if active_id.as_deref() == Some(orig_id.as_str()) {
                        activate_idx = Some(idx);
                    }
                    added += 1;
                }
                if let Some(idx) = activate_idx {
                    self.activate(idx);
                }
                self.save_settings();
                match (added, skipped) {
                    (0, s) => self.toast(format!("All {s} layouts from backup are already here")),
                    (a, 0) => self.toast(format!("Restored {a} layout{}", if a == 1 { "" } else { "s" })),
                    (a, s) => self.toast(format!("Restored {a} new layout{} ({s} already present)", if a == 1 { "" } else { "s" })),
                }
            }
            Err(e) => self.toast(format!("Couldn't import {name}: {e}")),
        }
    }

    fn ask(&mut self, ask: Ask, title: &str, initial: &str, hint: &str) {
        let p = prompt::TextPrompt { hint: hint.into(), max_len: 60, ..prompt::TextPrompt::new(ask.tag(), title, initial) };
        if prompt::request(p).is_err() {
            self.inline_ask = Some(InlineAsk { ask, title: title.into(), text: initial.into() });
        }
    }

    fn answer(&mut self, ask: Ask, text: String) {
        let text = text.trim().to_string();
        match ask {
            Ask::ControlLabel(id) => {
                self.edit.checkpoint(&self.layouts[self.active], "label");
                if let Some(c) = self.layouts[self.active].find_mut(id) {
                    c.label = text;
                }
                self.layout_changed();
            }
            Ask::PageName(i) => {
                self.edit.checkpoint(&self.layouts[self.active], "page-name");
                if let Some(p) = self.layouts[self.active].pages.get_mut(i) {
                    p.name = text;
                }
                self.layout_changed();
            }
            Ask::RenameLayout(id) => {
                if text.is_empty() {
                    return;
                }
                let name = self.unique_name(&text);
                if let Some(l) = self.layouts.iter_mut().find(|l| l.id == id) {
                    l.name = name;
                    self.store.save_layout(l);
                }
            }
            Ask::DeviceName => {
                if text.is_empty() || text == self.link.device_name() {
                    return;
                }
                if text.len() > crate::link::NAME_MAX_BYTES {
                    self.toast(format!(
                        "Too long: hosts see at most {} letters (fewer with accents or emoji)",
                        crate::link::NAME_MAX_BYTES
                    ));
                    return;
                }
                match self.link.set_device_name(&text) {
                    Ok(()) => self.toast(format!("Hosts now see \"{text}\"")),
                    Err(e) => self.toast(e),
                }
            }
        }
    }

    fn poll_platform(&mut self) {
        for a in prompt::take_answers() {
            if let (Some(ask), Some(text)) = (Ask::from_tag(&a.tag), a.text) {
                self.answer(ask, text);
            }
        }
        for r in files::take_results() {
            match (r.tag.as_str(), r.outcome) {
                ("import", FileOutcome::Picked(paths)) => {
                    for p in paths {
                        self.import_path(&p);
                    }
                }
                ("export", FileOutcome::Picked(paths)) => {
                    let (Some(path), Some(json)) = (paths.first(), self.export_json.take()) else { continue };
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    match std::fs::write(path, json).map_err(|e| e.to_string()).and_then(|()| files::finish_save(path)) {
                        Ok(()) => self.toast(format!("Saved {name}")),
                        Err(e) => self.toast(format!("Couldn't save {name}: {e}")),
                    }
                }
                ("export", FileOutcome::Cancelled) => self.export_json = None,
                (_, FileOutcome::Failed(e)) => self.toast(e),
                _ => {}
            }
        }
        for opened in files::take_opened() {
            match opened {
                Ok(path) => self.import_path(&path),
                Err(e) => self.toast(e),
            }
        }
    }

    fn import(&mut self) {
        files::request(FileRequest {
            tag: "import".into(),
            kind: FileKind::Open { multiple: true },
            title: "Import layout or backup".into(),
            filters: vec![("OpenRig BT MIDI layout or backup".into(), vec!["json".into()])],
            start_dir: None,
        });
    }

    fn export(&mut self, i: usize) {
        let l = &self.layouts[i];
        let name = format!("{}{}", crate::store::safe_file_name(&l.name), crate::model::FILE_EXT);
        self.export_json = Some(LayoutFile::new(l).to_json());
        files::request(FileRequest {
            tag: "export".into(),
            kind: FileKind::Save { default_name: name },
            title: "Export layout".into(),
            filters: vec![("OpenRig BT MIDI layout".into(), vec!["json".into()])],
            start_dir: None,
        });
    }

    fn backup_all(&mut self) {
        let active_id = self.layout().id.clone();
        let backup = BackupFile::new(&self.layouts, &active_id);
        let name = format!("OpenRig-BT-MIDI-Backup{}", crate::model::BACKUP_EXT);
        self.export_json = Some(backup.to_json());
        files::request(FileRequest {
            tag: "export".into(),
            kind: FileKind::Save { default_name: name },
            title: "Back up all layouts".into(),
            filters: vec![("OpenRig BT MIDI backup".into(), vec!["json".into()])],
            start_dir: None,
        });
    }

    fn share_backup(&mut self) {
        let active_id = self.layout().id.clone();
        let json = BackupFile::new(&self.layouts, &active_id).to_json();
        if !platform::share_text("OpenRig BT MIDI Backup", &json) {
            self.toast("Sharing works on the phone");
        }
    }

    fn apply_system(&mut self) {
        // The face test has more to show than fits a phone on its side.
        let o = if self.screen == Screen::Face { Orientation::Portrait } else { self.layout().orientation };
        if self.applied.orientation != Some(o) {
            window::set_orientation(match o {
                Orientation::Landscape => window::Orientation::Landscape,
                Orientation::Portrait => window::Orientation::Portrait,
            });
            self.applied.orientation = Some(o);
        }
        let playing = self.screen == Screen::Play;
        // Hands are on the guitar, not the screen.
        let awake = playing || self.screen == Screen::Face;
        if self.applied.awake != Some(awake) {
            window::set_keep_screen_on(awake);
            self.applied.awake = Some(awake);
        }
        if self.applied.play_mode != Some(playing) {
            window::set_immersive(playing);
            self.applied.play_mode = Some(playing);
            self.settle = Some(Instant::now() + Duration::from_millis(900));
        }
    }

    fn tick_tilt(&mut self) {
        let want = self.screen == Screen::Play && self.focused && self.layout().uses_tilt();
        if want != self.tilt_on {
            self.tilt_on = want;
            if want {
                motion::start();
            } else {
                motion::stop();
            }
        }
        if want {
            if let Some(t) = motion::latest() {
                if t.nanos != self.tilt_seen {
                    self.tilt_seen = t.nanos;
                    let outs = self.engine.tilt(&self.layouts[self.active], t.pitch, t.roll);
                    self.run(outs);
                }
            }
        }
    }

    fn frame(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let focused = ctx.input(|i| i.focused);
        if self.focused && !focused {
            let outs = self.engine.release_all(&self.layouts[self.active], now);
            self.run(outs);
            self.store.flush(Duration::from_millis(300));
        }
        self.focused = focused;

        self.poll_platform();
        self.link.set_trace(self.settings.latency_readout);
        self.link.tick(false);
        for msg in self.link.take_incoming() {
            self.engine.from_host(&self.layouts[self.active], &msg, now);
        }
        self.tick_tilt();
        self.face.keep(self.screen == Screen::Face && self.focused);
        self.apply_system();
        if self.layout_dirty.is_some_and(|t| t.elapsed() > Duration::from_millis(400)) && !self.edit.dragging() {
            self.store.save_layout(&self.layouts[self.active]);
            self.layout_dirty = None;
        }

        match self.screen {
            Screen::Play => play::show(self, ctx, now),
            Screen::Edit => edit::show(self, ctx, now),
            Screen::Layouts => screens::layouts(self, ctx, now),
            Screen::Templates => screens::templates(self, ctx, now),
            Screen::Settings => screens::settings(self, ctx),
            Screen::Face => face::show(self, ctx),
        }
        self.overlays(ctx);

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.updater.open {
                self.updater.open = false;
            } else if self.support.open {
                self.support.close_modal();
            } else {
                self.back();
            }
        }

        if self.settle.is_some_and(|t| now >= t) {
            self.settle = None;
        }
        let animating = self.settle.is_some()
            || self.engine.animating(now)
            || self.play.holding()
            || self.toast.is_some()
            || self.layout_dirty.is_some();
        if animating {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else {
            ctx.request_repaint_after(Duration::from_millis(1000));
        }
    }

    fn back(&mut self) {
        if self.inline_ask.take().is_some() || self.confirm_delete.take().is_some() {
            return;
        }
        self.screen = match self.screen {
            Screen::Play => {
                play::dismiss_card(self);
                Screen::Play
            }
            Screen::Edit => {
                if self.edit.selected.is_some() {
                    self.edit.selected = None;
                    Screen::Edit
                } else {
                    Screen::Play
                }
            }
            Screen::Templates => Screen::Layouts,
            Screen::Face => Screen::Settings,
            Screen::Layouts | Screen::Settings => Screen::Play,
        };
    }

    fn overlays(&mut self, ctx: &egui::Context) {
        if let Some((text, at)) = &self.toast {
            let age = at.elapsed().as_secs_f32();
            if age > 3.0 {
                self.toast = None;
            } else {
                let alpha = (3.0 - age).min(1.0);
                egui::Area::new(egui::Id::new("toast"))
                    .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -60.0))
                    .interactable(false)
                    .show(ctx, |ui| {
                        egui::Frame::new()
                            .fill(theme::CARD_HOVER.gamma_multiply(alpha))
                            .corner_radius(egui::CornerRadius::same(22))
                            .inner_margin(egui::Margin::symmetric(20, 12))
                            .show(ui, |ui| {
                                ui.label(egui::RichText::new(text.as_str()).color(theme::TEXT.gamma_multiply(alpha)))
                            });
                    });
            }
        }
        if let Some(mut ia) = self.inline_ask.take() {
            let mut done: Option<bool> = None;
            egui::Modal::new(egui::Id::new("inline-ask")).show(ctx, |ui| {
                ui.set_width(360.0);
                ui.heading(&ia.title);
                let r = ui.add(egui::TextEdit::singleline(&mut ia.text).desired_width(f32::INFINITY));
                r.request_focus();
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    done = Some(true);
                }
                ui.horizontal(|ui| {
                    if kit::button(ui, "OK", kit::Tone::Primary, false).clicked() {
                        done = Some(true);
                    }
                    if kit::button(ui, "Cancel", kit::Tone::Normal, false).clicked() {
                        done = Some(false);
                    }
                });
            });
            match done {
                Some(true) => self.answer(ia.ask, ia.text),
                Some(false) => {}
                None => self.inline_ask = Some(ia),
            }
        }
        if let Some(id) = self.confirm_delete.clone() {
            let name = self.layouts.iter().find(|l| l.id == id).map(|l| l.name.clone()).unwrap_or_default();
            let mut close = false;
            egui::Modal::new(egui::Id::new("confirm-delete")).show(ctx, |ui| {
                ui.set_width(340.0);
                ui.heading(format!("Delete \"{name}\"?"));
                ui.label("Its controls and pages go with it. Export it first to keep a copy.");
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if kit::button(ui, "Delete", kit::Tone::Danger, false).clicked() {
                        if let Some(i) = self.layouts.iter().position(|l| l.id == id) {
                            self.store.delete_layout(&id);
                            self.layouts.remove(i);
                            if self.layouts.is_empty() {
                                let l = crate::templates::footswitch();
                                self.store.save_layout(&l);
                                self.layouts.push(l);
                            }
                            let keep = if self.active >= self.layouts.len() || self.active == i {
                                0
                            } else if self.active > i {
                                self.active - 1
                            } else {
                                self.active
                            };
                            self.active = keep.min(self.layouts.len() - 1);
                            self.activate(self.active);
                            self.save_settings();
                        }
                        close = true;
                    }
                    if kit::button(ui, "Keep it", kit::Tone::Normal, false).clicked() {
                        close = true;
                    }
                });
            });
            if close {
                self.confirm_delete = None;
            }
        }
    }
}
