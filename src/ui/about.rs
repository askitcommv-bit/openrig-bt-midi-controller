//! OpenRig-styled Support & About modal (with live shout-outs wall from askit.fun/api/btmidi-shoutouts.php),
//! one-time welcome card, and touch-friendly Updates modal.

use super::kit;
use crate::platform;
use crate::support::{self, Shoutout, Support, SUPPORT_HOST, SUPPORT_URL};
use crate::theme;
use crate::updater::{Status as UpdateStatus, Updater};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, RichText, ScrollArea, Sense, Stroke, Vec2};

const SITE_URL: &str = "https://askit.fun";
const PRIMARY_FILL: Color32 = Color32::from_rgb(0xc8, 0x2c, 0x32);
const BODY_TEXT: Color32 = Color32::from_rgb(0xc8, 0xce, 0xd8);
const MONTHLY_BADGE_BG: Color32 = Color32::from_rgb(0x28, 0x22, 0x16);
const SUPPORTER_BADGE_BG: Color32 = Color32::from_rgb(0x18, 0x24, 0x2a);

/// One-time dismissible welcome card shown in Settings until dismissed once.
pub fn show_welcome_card(ui: &mut egui::Ui, support: &mut Support) {
    if support.prompt_seen() {
        return;
    }
    kit::card(ui, |ui| {
        ui.horizontal(|ui| {
            let (hr, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
            kit::paint_heart(ui.painter(), hr.center(), 15.0, theme::HEART);
            ui.label(RichText::new("OpenRig BT MIDI Controller is free").size(16.5).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if kit::button(ui, "Dismiss", kit::Tone::Quiet, false).clicked() {
                    support.dismiss_prompt();
                }
            });
        });
        ui.add_space(2.0);
        ui.label(
            RichText::new(
                "No ads, no tracking, nothing to pay. If it helps on stage or in the studio, you can support its development and leave a shout-out.",
            )
            .color(BODY_TEXT),
        );
        ui.label(
            RichText::new(
                "We only show this once. Tap the heart in the top bar anytime for About, Credits, and supporters' shout-outs.",
            )
            .size(13.0)
            .color(theme::MUTED),
        );
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let btn = egui::Button::new(RichText::new("Support & shout-outs").strong().color(Color32::WHITE))
                .fill(PRIMARY_FILL)
                .min_size(vec2(170.0, kit::TOUCH));
            if ui.add(btn).clicked() {
                support.open_modal();
            }
            if kit::button(ui, "Not now", kit::Tone::Normal, false).clicked() {
                support.dismiss_prompt();
            }
        });
    });
    ui.add_space(6.0);
}

/// Shows the Support & About modal (with live shout-outs wall) when `support.open` is true.
pub fn show_about(ctx: &egui::Context, support: &mut Support) {
    if !support.open {
        return;
    }
    let snap = support.wall_snapshot();
    if snap.loading {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }

    let screen = ctx.screen_rect();
    let max_w = (screen.width() - 32.0).clamp(280.0, 540.0);
    let max_h = (screen.height() - 32.0).max(200.0);
    let mut keep_open = true;

    // Tapping outside the dialog dismisses it cleanly on touch screens.
    egui::Area::new(egui::Id::new("about-scrim"))
        .fixed_pos(screen.min)
        .order(egui::Order::Middle)
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(r, CornerRadius::ZERO, Color32::from_black_alpha(140));
            if resp.clicked() {
                keep_open = false;
            }
        });

    egui::Window::new("Support & About")
        .id(egui::Id::new("btmidi_support_about_modal"))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .default_width(max_w)
        .max_width(max_w)
        .max_height(max_h)
        .frame(
            egui::Frame::window(&ctx.style())
                .fill(theme::PANEL)
                .stroke(kit::line(1.0, theme::LINE))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.set_width(max_w - 32.0);
            ui.horizontal(|ui| {
                let (hr, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                kit::paint_heart(ui.painter(), hr.center(), 18.0, theme::HEART);
                ui.label(RichText::new("Support & About").size(19.0).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if kit::button(ui, "Close", kit::Tone::Normal, false).clicked() {
                        keep_open = false;
                    }
                });
            });
            ui.add_space(6.0);

            ScrollArea::vertical()
                .max_height((max_h - 96.0).max(160.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("OpenRig BT MIDI Controller").size(16.5).strong());
                        ui.label(RichText::new(crate::build_label()).size(13.5).color(theme::MUTED));
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Free, open-source universal Bluetooth LE MIDI controller with no ads and no tracking. Support from the musicians who use it keeps it free and funds real-device testing and new controls.",
                        )
                        .color(BODY_TEXT),
                    );
                    ui.add_space(8.0);

                    ui.horizontal_wrapped(|ui| {
                        let support_btn = egui::Button::new(
                            RichText::new("Support OpenRig BT MIDI").strong().color(Color32::WHITE),
                        )
                        .fill(PRIMARY_FILL)
                        .min_size(vec2(190.0, kit::TOUCH));
                        if ui.add(support_btn).clicked() {
                            support.open_support_page();
                        }
                        if kit::button(ui, SUPPORT_HOST, kit::Tone::Quiet, false)
                            .on_hover_text(SUPPORT_URL)
                            .clicked()
                        {
                            support.open_support_page();
                        }
                    });

                    ui.add_space(10.0);

                    let shoutouts = snap.wall.as_ref().map(|w| w.shoutouts.as_slice()).unwrap_or(&[]);
                    let count = snap.wall.as_ref().map(|w| {
                        if w.total > 0 { w.total as usize } else { w.shoutouts.len() }
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Supporters' shout-outs").size(15.5).strong());
                        if let Some(c) = count.filter(|_| !shoutouts.is_empty()) {
                            ui.label(RichText::new(format!("({c})")).size(14.0).color(theme::MUTED));
                        }
                    });
                    ui.add_space(4.0);

                    egui::Frame::new()
                        .fill(theme::BG)
                        .stroke(kit::line(1.0, theme::LINE))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            if shoutouts.is_empty() {
                                ui.add_space(8.0);
                                if snap.loading {
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label(RichText::new("Loading shout-outs...").color(theme::MUTED));
                                    });
                                } else {
                                    ui.label(
                                        RichText::new(
                                            "No shout-outs yet. Be among the first to support OpenRig BT MIDI Controller.",
                                        )
                                        .color(theme::MUTED),
                                    );
                                }
                                ui.add_space(8.0);
                            } else {
                                for (idx, item) in shoutouts.iter().enumerate() {
                                    if idx > 0 {
                                        ui.add_space(6.0);
                                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                                        ui.painter().line_segment(
                                            [pos2(r.left(), r.center().y), pos2(r.right(), r.center().y)],
                                            Stroke::new(1.0_f32, theme::LINE.gamma_multiply(0.6)),
                                        );
                                        ui.add_space(6.0);
                                    }
                                    shoutout_row(ui, item);
                                }
                                if !snap.loading && !snap.live {
                                    if let Some(fetched_at) = snap.wall.as_ref().map(|w| w.fetched_at).filter(|&t| t > 0) {
                                        ui.add_space(6.0);
                                        ui.label(
                                            RichText::new(support::stale_notice(fetched_at, support::now_ms()))
                                                .size(12.5)
                                                .color(theme::MUTED),
                                        );
                                    }
                                }
                            }
                        });

                    ui.add_space(10.0);
                    kit::heading(ui, "About & Credits");
                    kit::card(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if kit::button(ui, "GitHub", kit::Tone::Normal, false).clicked() {
                                platform::open_url(&format!("https://github.com/{}", crate::UPDATE_REPO));
                            }
                            if kit::button(ui, "askit.fun", kit::Tone::Normal, false).clicked() {
                                platform::open_url(SITE_URL);
                            }
                        });
                        ui.add_space(6.0);
                        credit_row(ui, "egui / eframe", "The interface (MIT / Apache-2.0)", "https://github.com/emilk/egui");
                        ui.add_space(4.0);
                        credit_row(ui, "LiteRT", "Runs the face models on the phone (Apache-2.0)", "https://github.com/google-ai-edge/LiteRT");
                        ui.add_space(4.0);
                        credit_row(ui, "MediaPipe face models", "Find the face and its points (Apache-2.0)", "https://ai.google.dev/edge/mediapipe/solutions/vision/face_landmarker");
                        ui.add_space(4.0);
                        credit_row(
                            ui,
                            "BLE-MIDI 1.0",
                            "The MIDI Association's MIDI over Bluetooth Low Energy specification",
                            "https://midi.org/midi-over-bluetooth-low-energy-ble-midi",
                        );
                    });

                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(
                            "OpenRig BT MIDI Controller by askit.fun: free and open source (MIT / Apache-2.0). No account, no analytics: layouts stay on this device unless you back up or export them; the app goes online only for GitHub updates, the supporters wall when opened, and links you tap.",
                        )
                        .size(13.0)
                        .color(theme::MUTED),
                    );
                });
        });

    if !keep_open {
        support.close_modal();
    }
}

fn shoutout_row(ui: &mut egui::Ui, item: &Shoutout) {
    let recurring = support::is_recurring(item);
    let badge = support::frequency_badge(item);
    let badge_fg = if recurring { theme::WARN } else { theme::CYAN };
    let badge_bg = if recurring { MONTHLY_BADGE_BG } else { SUPPORTER_BADGE_BG };
    let meta = support::format_meta(item);

    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(item.name.trim()).strong().color(theme::TEXT));
        egui::Frame::new()
            .fill(badge_bg)
            .stroke(Stroke::new(1.0_f32, badge_fg.gamma_multiply(0.5)))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::symmetric(7, 2))
            .show(ui, |ui| {
                ui.label(RichText::new(badge).size(11.5).strong().color(badge_fg));
            });
        if !meta.is_empty() {
            ui.label(RichText::new(meta).size(12.5).color(theme::MUTED));
        }
    });
    let msg = item.message.trim();
    if !msg.is_empty() {
        ui.label(RichText::new(msg).size(14.0).color(BODY_TEXT));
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

    // Tapping outside the dialog dismisses it cleanly on touch screens.
    egui::Area::new(egui::Id::new("updater-scrim"))
        .fixed_pos(screen.min)
        .order(egui::Order::Middle)
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(r, CornerRadius::ZERO, Color32::from_black_alpha(120));
            if resp.clicked() {
                keep_open = false;
            }
        });

    egui::Window::new("Updates")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .default_width(max_w)
        .max_width(max_w)
        .max_height(max_h)
        .frame(
            egui::Frame::window(&ctx.style())
                .fill(theme::PANEL)
                .stroke(kit::line(1.0, theme::LINE))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.set_width(max_w - 32.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Updates").size(20.0).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if kit::button(ui, "Close", kit::Tone::Normal, false).clicked() {
                        keep_open = false;
                    }
                });
            });
            ui.add_space(6.0);
            ScrollArea::vertical()
                .max_height((max_h - 96.0).max(160.0))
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
                        UpdateStatus::Downloading { info, received, total, phase } => {
                            ui.label(format!("Downloading {}...", info.window_label()));
                            let frac = total.filter(|&t| t > 0).map(|t| (received as f32 / t as f32).clamp(0.0, 1.0));
                            let mb = received as f32 / (1024.0 * 1024.0);
                            let label = match total {
                                Some(t) if t > 0 => format!("{mb:.1} / {:.1} MB", t as f32 / (1024.0 * 1024.0)),
                                _ => format!("{mb:.1} MB"),
                            };
                            ui.add(egui::ProgressBar::new(frac.unwrap_or(0.0)).text(label).fill(theme::CYAN));
                            ui.label(RichText::new(phase).color(theme::CYAN));
                            if updater.needs_permission() {
                                ui.add_space(8.0);
                                kit::card(ui, |ui| {
                                    ui.label(RichText::new("Android needs your OK once").strong().color(theme::WARN));
                                    ui.label("While it downloads, tap Open Android settings, turn on \"Allow from this source\", then come back here: the update installs automatically.");
                                    ui.add_space(4.0);
                                    if kit::button(ui, "Open Android settings", kit::Tone::Primary, false).clicked() {
                                        #[cfg(target_os = "android")]
                                        crate::platform::android::installer::open_settings();
                                    }
                                });
                            }
                            ui.add_space(6.0);
                            if kit::button(ui, "Cancel", kit::Tone::Normal, false).clicked() {
                                updater.cancel_download();
                            }
                        }
                        UpdateStatus::ReadyToInstall { info, apk_path, note } => {
                            let needs_perm = updater.needs_permission();
                            ui.label(
                                RichText::new(format!("{} is downloaded and verified", info.window_label()))
                                    .strong()
                                    .color(theme::OK),
                            );
                            if let Some(n) = note {
                                ui.label(RichText::new(n).color(theme::TEXT));
                            } else if needs_perm {
                                ui.label("Turn on \"Allow from this source\" in Android Settings, then come back here to install.");
                            } else {
                                ui.label("Tap Install to update. Android may ask you to confirm.");
                            }
                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                if needs_perm {
                                    if kit::button(ui, "Open Android settings", kit::Tone::Primary, false).clicked() {
                                        #[cfg(target_os = "android")]
                                        crate::platform::android::installer::open_settings();
                                    }
                                } else if kit::button(ui, "Install", kit::Tone::Primary, false).clicked() {
                                    updater.retry_install(info, apk_path);
                                }
                                if kit::button(ui, "Cancel", kit::Tone::Normal, false).clicked() {
                                    updater.cancel_download();
                                }
                            });
                        }
                        UpdateStatus::Installing { info, message, .. } => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(format!("Installing {}...", info.window_label()));
                            });
                            ui.label(RichText::new(message).color(theme::MUTED));
                            ui.label(
                                RichText::new("The app closes while Android replaces it. If it doesn't reopen by itself, open it again.")
                                    .size(13.0)
                                    .color(theme::MUTED),
                            );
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
