//! OpenRig-styled About & Support and Updates modals that scroll cleanly on short landscape screens.

use super::kit;
use crate::platform;
use crate::theme;
use crate::updater::{Status as UpdateStatus, Updater};
use eframe::egui::{self, Align2, Color32, CornerRadius, RichText, ScrollArea, Vec2};

const SITE_URL: &str = "https://askit.fun";
const SUPPORT_URL: &str = "https://askit.fun/openrig/support/?app=btmidi";

/// Shows the About & Support modal when `open` is true.
pub fn show_about(ctx: &egui::Context, open: &mut bool) {
    if !*open {
        return;
    }
    let screen = ctx.screen_rect();
    let max_w = (screen.width() - 32.0).clamp(280.0, 520.0);
    let max_h = (screen.height() - 32.0).max(200.0);
    let mut keep_open = true;

    egui::Window::new("About OpenRig BT Midi")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(egui::vec2(max_w, 0.0))
        .max_height(max_h)
        .frame(
            egui::Frame::window(&ctx.style())
                .fill(theme::PANEL)
                .stroke(kit::line(1.0, theme::LINE))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ctx, |ui| {
            ScrollArea::vertical()
                .max_height((max_h - 68.0).max(120.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("OpenRig BT Midi").size(20.0).strong());
                        ui.label(RichText::new(crate::build_label()).color(theme::MUTED));
                    });
                    ui.add_space(4.0);
                    ui.label(
                        "Standalone Bluetooth LE MIDI 1.0 controller for phones and tablets, designed in the OpenRig visual language for OpenRig and any standard BLE MIDI host (macOS, iOS, Windows, Linux, DAWs, synths, and hardware adapters).",
                    );

                    ui.add_space(10.0);
                    kit::card(ui, |ui| {
                        ui.label(RichText::new("Support OpenRig").size(16.0).strong().color(theme::TEXT));
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new("Free, open source, no ads and no tracking. If this app helps on stage or in the studio, you can support the project at askit.fun.")
                                .color(theme::MUTED),
                        );
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            if kit::button(ui, "Support OpenRig", kit::Tone::Primary, false).clicked() {
                                platform::open_url(SUPPORT_URL);
                            }
                            if kit::button(ui, "askit.fun", kit::Tone::Normal, false).clicked() {
                                platform::open_url(SITE_URL);
                            }
                            if kit::button(ui, "GitHub", kit::Tone::Normal, false).clicked() {
                                platform::open_url(&format!("https://github.com/{}", crate::UPDATE_REPO));
                            }
                        });
                    });

                    ui.add_space(10.0);
                    kit::heading(ui, "Credits & Specifications");
                    kit::card(ui, |ui| {
                        credit_row(ui, "egui / eframe", "The interface (MIT / Apache-2.0)", "https://github.com/emilk/egui");
                        ui.add_space(4.0);
                        credit_row(
                            ui,
                            "BLE-MIDI 1.0",
                            "The MIDI Association's MIDI over Bluetooth Low Energy specification",
                            "https://midi.org/midi-over-bluetooth-low-energy-ble-midi",
                        );
                    });

                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(
                            "OpenRig BT Midi by askit.fun: free and open source (MIT / Apache-2.0). No account, no analytics: layouts stay on this device unless you export them; the app goes online only to check GitHub for updates and when you open a link.",
                        )
                        .size(13.0)
                        .color(theme::MUTED),
                    );
                });
        });

    if !keep_open {
        *open = false;
    }
}

fn credit_row(ui: &mut egui::Ui, name: &str, desc: &str, url: &str) {
    ui.horizontal_wrapped(|ui| {
        if ui.link(RichText::new(name).strong().color(theme::CYAN)).clicked() {
            platform::open_url(url);
        }
        ui.label(RichText::new(desc).color(theme::MUTED));
    });
}

/// Shows the Updates modal when `updater.open` is true.
pub fn show_updater(ctx: &egui::Context, updater: &mut Updater) {
    if !updater.open {
        return;
    }
    let screen = ctx.screen_rect();
    let max_w = (screen.width() - 32.0).clamp(280.0, 500.0);
    let max_h = (screen.height() - 32.0).max(200.0);
    let mut keep_open = true;

    egui::Window::new("Updates")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(egui::vec2(max_w, 0.0))
        .max_height(max_h)
        .frame(
            egui::Frame::window(&ctx.style())
                .fill(theme::PANEL)
                .stroke(kit::line(1.0, theme::LINE))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ctx, |ui| {
            ScrollArea::vertical()
                .max_height((max_h - 68.0).max(120.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(format!("Installed: {}", crate::build_label())).color(theme::MUTED));
                    ui.add_space(8.0);

                    match updater.status() {
                        UpdateStatus::Idle | UpdateStatus::Checking => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label("Checking GitHub for the latest release...");
                            });
                        }
                        UpdateStatus::UpToDate { note } => {
                            ui.label(RichText::new("You are on the latest release.").color(theme::OK).strong());
                            if let Some(n) = note {
                                ui.label(RichText::new(n).color(theme::MUTED));
                            }
                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                if kit::button(ui, "Check again", kit::Tone::Normal, false).clicked() {
                                    updater.start_check(false);
                                }
                                if kit::button(ui, "Open GitHub releases", kit::Tone::Normal, false).clicked() {
                                    platform::open_url(&Updater::releases_url());
                                }
                            });
                        }
                        UpdateStatus::Available(info) => {
                            ui.label(
                                RichText::new(format!("Update available: {}", info.window_label()))
                                    .color(theme::OK)
                                    .size(18.0)
                                    .strong(),
                            );
                            if !info.notes.is_empty() {
                                ui.add_space(6.0);
                                kit::card(ui, |ui| {
                                    ui.label(&info.notes);
                                });
                            }
                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                if kit::button(ui, "Download & install", kit::Tone::Primary, false).clicked() {
                                    updater.start_download_and_install(info.clone());
                                }
                                if kit::button(ui, "Release page", kit::Tone::Normal, false).clicked() {
                                    platform::open_url(&info.html_url);
                                }
                            });
                        }
                        UpdateStatus::Downloading { info, received, total } => {
                            ui.label(format!("Downloading {}...", info.window_label()));
                            let frac = total.filter(|&t| t > 0).map(|t| (received as f32 / t as f32).clamp(0.0, 1.0));
                            let mb = received as f32 / (1024.0 * 1024.0);
                            let label = match total {
                                Some(t) if t > 0 => format!("{mb:.1} / {:.1} MB", t as f32 / (1024.0 * 1024.0)),
                                _ => format!("{mb:.1} MB"),
                            };
                            ui.add(egui::ProgressBar::new(frac.unwrap_or(0.0)).text(label).fill(theme::CYAN));
                            ui.add_space(6.0);
                            if kit::button(ui, "Cancel", kit::Tone::Normal, false).clicked() {
                                updater.cancel_download();
                            }
                        }
                        UpdateStatus::NeedsPermission { info, apk_path } => {
                            ui.label(RichText::new("Allow installing updates").strong().color(theme::WARN));
                            ui.label("Turn on \"Allow from this source\" in Android Settings, then come back here.");
                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                if kit::button(ui, "Open Android settings", kit::Tone::Primary, false).clicked() {
                                    #[cfg(target_os = "android")]
                                    crate::platform::android::installer::open_settings();
                                }
                                if kit::button(ui, "Install now", kit::Tone::Normal, false).clicked() {
                                    updater.retry_install(info, apk_path);
                                }
                            });
                        }
                        UpdateStatus::Installing { info, message } => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(format!("Installing {}...", info.window_label()));
                            });
                            ui.label(RichText::new(message).color(theme::MUTED));
                        }
                        UpdateStatus::Error(err) => {
                            ui.label(RichText::new(err).color(Color32::from_rgb(0xef, 0x5b, 0x5b)));
                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                if kit::button(ui, "Try again", kit::Tone::Primary, false).clicked() {
                                    updater.start_check(false);
                                }
                                if kit::button(ui, "Open GitHub releases", kit::Tone::Normal, false).clicked() {
                                    platform::open_url(&Updater::releases_url());
                                }
                            });
                        }
                    }
                });
        });

    if !keep_open {
        updater.open = false;
    }
}
