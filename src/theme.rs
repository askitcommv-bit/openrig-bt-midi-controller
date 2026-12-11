//! OpenRig visual design language: dark palette, egui styling, system symbol fallback fonts,
//! and vector Undo/Redo toolbar icons.

use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, Pos2, Shape, Stroke, Visuals};
use std::path::PathBuf;
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(0x12, 0x14, 0x18);
pub const PANEL: Color32 = Color32::from_rgb(0x1a, 0x1d, 0x23);
pub const CARD: Color32 = Color32::from_rgb(0x22, 0x26, 0x2e);
pub const CARD_HOVER: Color32 = Color32::from_rgb(0x2a, 0x2f, 0x39);
pub const LINE: Color32 = Color32::from_rgb(0x33, 0x38, 0x43);
pub const TEXT: Color32 = Color32::from_rgb(0xe6, 0xe8, 0xec);
pub const MUTED: Color32 = Color32::from_rgb(0x8a, 0x91, 0x9e);
pub const OK: Color32 = Color32::from_rgb(0x4c, 0xd1, 0x7a);
pub const WARN: Color32 = Color32::from_rgb(0xf2, 0xb1, 0x3c);
pub const ERR: Color32 = Color32::from_rgb(0xef, 0x5b, 0x5b);
pub const CYAN: Color32 = Color32::from_rgb(75, 215, 235);
#[allow(dead_code)]
pub const HEART: Color32 = Color32::from_rgb(0xe0, 0x3a, 0x3e);

pub fn apply(ctx: &egui::Context) {
    let mut v = Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = BG;
    v.faint_bg_color = CARD;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = Color32::from_rgb(0x3a, 0x6f, 0xd8);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::same(6);
    }
    v.widgets.inactive.weak_bg_fill = CARD;
    v.widgets.hovered.weak_bg_fill = CARD_HOVER;
    v.window_corner_radius = CornerRadius::same(10);
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
    });
    install_fallback_fonts(ctx);
}

fn install_fallback_fonts(ctx: &egui::Context) {
    let mut candidates: Vec<(&'static str, PathBuf)> = Vec::new();
    #[cfg(windows)]
    {
        let sys_root = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let fonts_dir = sys_root.join("Fonts");
        candidates.push(("openrig_segoe_ui", fonts_dir.join("segoeui.ttf")));
        candidates.push(("openrig_segoe_sym", fonts_dir.join("seguisym.ttf")));
    }
    #[cfg(target_os = "macos")]
    {
        candidates.push(("openrig_apple_symbols", PathBuf::from("/System/Library/Fonts/Apple Symbols.ttf")));
        candidates.push(("openrig_arial_unicode", PathBuf::from("/System/Library/Fonts/Supplemental/Arial Unicode.ttf")));
    }
    #[cfg(target_os = "android")]
    {
        candidates.push(("openrig_android_roboto", PathBuf::from("/system/fonts/Roboto-Regular.ttf")));
        candidates.push(("openrig_android_noto_sym", PathBuf::from("/system/fonts/NotoSansSymbols-Regular-Subsetted.ttf")));
        candidates.push(("openrig_android_noto_sym2", PathBuf::from("/system/fonts/NotoSansSymbols-Regular-Subsetted2.ttf")));
    }
    #[cfg(all(not(windows), not(target_os = "macos"), not(target_os = "android")))]
    {
        for (idx, path) in [
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/noto/NotoSansSymbols-Regular.ttf",
            "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
        ]
        .iter()
        .enumerate()
        {
            candidates.push((
                match idx {
                    0 => "openrig_dejavu_deb",
                    1 => "openrig_dejavu_fed",
                    2 => "openrig_dejavu_arch",
                    3 => "openrig_noto_sym",
                    _ => "openrig_noto_sym2",
                },
                PathBuf::from(path),
            ));
        }
    }

    let mut fonts = egui::FontDefinitions::default();
    let mut inserted = Vec::new();
    for (name, path) in candidates {
        if let Ok(bytes) = std::fs::read(&path) {
            fonts.font_data.insert(name.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
            inserted.push(name.to_owned());
        }
    }
    if inserted.is_empty() {
        return;
    }

    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        if let Some(list) = fonts.families.get_mut(&family) {
            let pos = 1.min(list.len());
            for (offset, name) in inserted.iter().enumerate() {
                list.insert(pos + offset, name.clone());
            }
        }
    }
    ctx.set_fonts(fonts);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Undo,
    Redo,
}

const ICON_SIZE: f32 = 14.0;

pub fn icon_button(ui: &mut egui::Ui, icon: Icon, enabled: bool) -> egui::Response {
    let h = ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y;
    let h = h.max(ui.spacing().interact_size.y);
    let w = h + 2.0 * ui.spacing().button_padding.x.min(6.0);
    let resp = ui.add_enabled(enabled, egui::Button::new("").min_size(vec2(w, h)));
    if ui.is_rect_visible(resp.rect) {
        let fg = if !enabled {
            ui.visuals().weak_text_color().gamma_multiply(0.6)
        } else {
            ui.style().interact(&resp).text_color()
        };
        let s = ICON_SIZE.min(resp.rect.width()).min(resp.rect.height());
        let c = resp.rect.center();
        let stroke = Stroke::new((s / 9.0).max(1.4), fg);
        paint_turn_arrow(ui.painter(), c, s, stroke, icon == Icon::Redo);
    }
    resp
}

fn paint_turn_arrow(painter: &egui::Painter, c: Pos2, s: f32, stroke: Stroke, forward: bool) {
    let dir = if forward { -1.0 } else { 1.0 };
    let mx = |x: f32| c.x + dir * x;
    let r = s * 0.30;
    let top = c.y - s * 0.22;
    let centre = pos2(mx(s * 0.12), top + r);
    let n = 14;
    let mut pts = vec![pos2(mx(-s * 0.40), top)];
    for i in 0..=n {
        let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / n as f32;
        pts.push(pos2(centre.x + dir * r * a.cos(), centre.y + r * a.sin()));
    }
    pts.push(pos2(mx(-s * 0.10), top + 2.0 * r));
    painter.add(Shape::line(pts, stroke));
    let tip = pos2(mx(-s * 0.44), top);
    let h = s * 0.24;
    painter.add(Shape::line(vec![pos2(mx(-s * 0.44 + h), top - h), tip, pos2(mx(-s * 0.44 + h), top + h)], stroke));
}
