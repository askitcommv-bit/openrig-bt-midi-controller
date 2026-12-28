//! Drawing a control from its definition and its live state. Play mode, the editor and the layout
//! previews all draw through here, so what you edit is what you play.

use super::kit::{self, mix, rgb, text_on};
use crate::engine::{CtlState, Sight};
use crate::midi;
use crate::model::{source_name, Continuous, Control, Kind, Motion, PadAction, PadMode, PageTarget, TextSize, TiltAxis};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape, StrokeKind};
use crate::theme;
use openrig_face::Source;
use std::f32::consts::PI;
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub struct Opts {
    /// Captions with what the control sends.
    pub show_midi: bool,
    pub now: Instant,
    /// A small preview (layout cards): no captions, thinner strokes.
    pub mini: bool,
    /// Currently visible page index (lights direct Page { index } buttons).
    pub current_page: usize,
}

fn radius(r: Rect) -> CornerRadius {
    CornerRadius::same((r.width().min(r.height()) * 0.12).clamp(4.0, 22.0) as u8)
}

fn label_size(r: Rect, mini: bool) -> f32 {
    if mini {
        (r.width().min(r.height()) * 0.28).clamp(5.0, 14.0)
    } else {
        (r.width().min(r.height()) * 0.24).clamp(13.0, 56.0)
    }
}

fn caption(p: &Painter, r: Rect, text: &str, color: Color32) {
    if text.is_empty() || r.height() < 70.0 {
        return;
    }
    let size = (r.height() * 0.085).clamp(11.0, 15.0);
    let g = kit::fit_text(p, text, size, 9.0, r.width() - 12.0, color);
    p.galley(pos2(r.center().x - g.size().x / 2.0, r.bottom() - g.size().y - (r.height() * 0.06).clamp(6.0, 14.0)), g, color);
}

pub fn control(p: &Painter, r: Rect, c: &Control, st: &CtlState, o: Opts) {
    let color = rgb(c.color);
    match &c.kind {
        Kind::Pad { mode, action } => pad(p, r, c, color, *mode, action, st, o),
        Kind::Fader { target, range, .. } => {
            let caption_text = if o.show_midi { midi::describe_continuous(target) } else { String::new() };
            fader(p, r, &c.label, color, st.v[0], &midi::format_value(target, range, st.raw[0]), &caption_text, st, o)
        }
        Kind::Knob { target, range } => {
            let caption_text = if o.show_midi { midi::describe_continuous(target) } else { String::new() };
            knob(p, r, &c.label, color, st.v[0], &midi::format_value(target, range, st.raw[0]), &caption_text, st, o)
        }
        Kind::Xy { x, y, .. } => xy(p, r, c, color, st, o, (midi::describe_continuous(x), midi::describe_continuous(y))),
        Kind::Text { size, filled } => text(p, r, &c.label, color, *size, *filled, o),
        Kind::Tilt { axis, target, range, .. } => tilt(p, r, c, color, *axis, st, o, &midi::format_value(target, range, st.raw[0]), target),
        Kind::Motion { motion: m, target, range } => motion(p, r, c, color, m, st, o, &midi::format_value(target, range, st.raw[0]), target),
    }
}

#[allow(clippy::too_many_arguments)]
fn pad(p: &Painter, r: Rect, c: &Control, color: Color32, mode: PadMode, action: &PadAction, st: &CtlState, o: Opts) {
    let active_page = !o.mini
        && matches!(action, PadAction::Page { target: PageTarget::Page { index } } if *index == o.current_page);
    let lit = st.on || st.held > 0 || active_page;
    let cr = radius(r);
    let fill = if lit { mix(color, Color32::BLACK, 0.08) } else { mix(theme::CARD, color, 0.14) };
    let stroke = if lit { color } else { mix(theme::LINE, color, 0.55) };
    // The glow of a lit pad.
    if lit && !o.mini {
        for (grow, a) in [(10.0, 0.10), (5.0, 0.18)] {
            p.rect_filled(r.expand(grow), CornerRadius::same(cr.nw.saturating_add(grow as u8)), color.gamma_multiply(a));
        }
    }
    p.rect(r, cr, fill, kit::line(if o.mini { 1.0 } else { 2.0 }, stroke), StrokeKind::Inside);
    // The strike flash: white, fading in 260 ms.
    if let Some(t) = st.struck {
        let age = o.now.saturating_duration_since(t).as_secs_f32();
        if age < 0.26 {
            p.rect_filled(r, cr, Color32::WHITE.gamma_multiply(0.38 * (1.0 - age / 0.26)));
        }
    }
    let fg = if lit { text_on(fill) } else { theme::TEXT };
    let size = label_size(r, o.mini);
    if !c.label.is_empty() {
        let g = kit::fit_text(p, &c.label, size, if o.mini { 4.0 } else { 11.0 }, r.width() - 14.0, fg);
        let dy = if o.show_midi && !o.mini && r.height() >= 70.0 { -r.height() * 0.04 } else { 0.0 };
        p.galley(r.center() - g.size() / 2.0 + vec2(0.0, dy), g, fg);
    }
    if !o.mini {
        if o.show_midi {
            caption(p, r, &midi::describe_pad(action), if lit { fg.gamma_multiply(0.7) } else { theme::MUTED });
        }
        // A latched pad shows its light in the corner.
        if mode == PadMode::Toggle && !matches!(action, PadAction::Program { .. } | PadAction::Page { .. }) {
            let d = (r.width().min(r.height()) * 0.07).clamp(5.0, 9.0);
            let at = pos2(r.right() - d * 2.2, r.top() + d * 2.2);
            p.circle(at, d, if st.on { fg } else { Color32::TRANSPARENT }, kit::line(1.5, if st.on { fg } else { theme::MUTED }));
        }
        if let Some(t) = st.from_host {
            let age = o.now.saturating_duration_since(t);
            if age < Duration::from_millis(400) {
                p.rect_stroke(r.expand(3.0), cr, kit::line(2.0, Color32::WHITE.gamma_multiply(0.5 * (1.0 - age.as_secs_f32() / 0.4))), StrokeKind::Outside);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn fader(p: &Painter, r: Rect, label: &str, color: Color32, v: f32, value: &str, caption_text: &str, st: &CtlState, o: Opts) {
    let cr = radius(r);
    p.rect(r, cr, theme::CARD, kit::line(1.0, if st.held > 0 { color } else { theme::LINE }), StrokeKind::Inside);
    let vertical = r.height() >= r.width();
    let pad = (r.width().min(r.height()) * 0.25).min(0.12 * if vertical { r.height() } else { r.width() });
    // Text above (vertical) or to the left (horizontal) stays out of the track.
    let (track, text_rect) = if vertical {
        let head = if o.mini { 0.0 } else { (r.height() * 0.14).clamp(0.0, 46.0) };
        (Rect::from_min_max(pos2(r.left() + r.width() * 0.22, r.top() + pad.max(head)), pos2(r.right() - r.width() * 0.22, r.bottom() - pad)), r)
    } else {
        (Rect::from_min_max(pos2(r.left() + pad, r.top() + r.height() * 0.25), pos2(r.right() - pad, r.bottom() - r.height() * 0.25)), r)
    };
    let tr = CornerRadius::same((track.width().min(track.height()) * 0.3).clamp(2.0, 14.0) as u8);
    p.rect_filled(track, tr, theme::BG);
    let filled = if vertical {
        Rect::from_min_max(pos2(track.left(), egui::lerp(track.bottom()..=track.top(), v)), track.max)
    } else {
        Rect::from_min_max(track.min, pos2(egui::lerp(track.left()..=track.right(), v), track.bottom()))
    };
    p.rect_filled(filled, tr, mix(color, theme::BG, 0.25));
    // The thumb line.
    let thumb = if vertical {
        let y = filled.top();
        Rect::from_center_size(pos2(track.center().x, y), vec2(track.width() + 10.0, (r.height() * 0.018).clamp(3.0, 7.0)))
    } else {
        let x = filled.right();
        Rect::from_center_size(pos2(x, track.center().y), vec2((r.width() * 0.018).clamp(3.0, 7.0), track.height() + 10.0))
    };
    p.rect_filled(thumb, CornerRadius::same(3), if st.held > 0 { Color32::WHITE } else { color });
    if o.mini {
        return;
    }
    let size = (r.width().min(r.height()) * 0.2).clamp(12.0, 22.0);
    if vertical {
        let g = kit::fit_text(p, label, size, 10.0, r.width() - 8.0, theme::TEXT);
        p.galley(pos2(r.center().x - g.size().x / 2.0, r.top() + 6.0), g, theme::TEXT);
        p.text(pos2(r.center().x, track.bottom() + pad * 0.5), Align2::CENTER_CENTER, value, FontId::proportional((size * 0.75).max(11.0)), theme::MUTED);
    } else {
        p.text(pos2(text_rect.left() + 10.0, r.top() + r.height() * 0.13), Align2::LEFT_CENTER, label, FontId::proportional(size.min(r.height() * 0.2)), theme::TEXT);
        p.text(pos2(r.right() - 10.0, r.top() + r.height() * 0.13), Align2::RIGHT_CENTER, value, FontId::proportional((size * 0.75).max(11.0)), theme::MUTED);
    }
    if !caption_text.is_empty() && !vertical {
        p.text(pos2(r.center().x, r.bottom() - r.height() * 0.12), Align2::CENTER_CENTER, caption_text, FontId::proportional(12.0), theme::MUTED);
    }
}

fn arc(center: Pos2, rad: f32, from: f32, to: f32) -> Vec<Pos2> {
    let n = ((to - from).abs() / (PI / 40.0)).ceil().max(2.0) as usize;
    (0..=n).map(|i| {
        let a = from + (to - from) * i as f32 / n as f32;
        center + vec2(a.cos(), a.sin()) * rad
    }).collect()
}

#[allow(clippy::too_many_arguments)]
fn knob(p: &Painter, r: Rect, label: &str, color: Color32, v: f32, value: &str, caption_text: &str, st: &CtlState, o: Opts) {
    let cr = radius(r);
    p.rect(r, cr, theme::CARD, kit::line(1.0, if st.held > 0 { color } else { theme::LINE }), StrokeKind::Inside);
    let label_h = if o.mini { 0.0 } else { (r.height() * 0.2).clamp(18.0, 36.0) };
    let area = Rect::from_min_max(r.min + vec2(6.0, 6.0), pos2(r.right() - 6.0, r.bottom() - label_h - 4.0));
    let rad = (area.width().min(area.height()) / 2.0 - 4.0).max(4.0);
    let c = area.center();
    let w = (rad * 0.16).clamp(2.0, 12.0);
    let (a0, a1) = (0.75 * PI, 2.25 * PI);
    p.add(Shape::line(arc(c, rad - w / 2.0, a0, a1), kit::line(w, theme::BG)));
    let av = a0 + (a1 - a0) * v;
    if v > 0.001 {
        p.add(Shape::line(arc(c, rad - w / 2.0, a0, av), kit::line(w, color)));
    }
    let inner = rad - w * 1.6;
    p.circle_filled(c, inner, mix(theme::PANEL, color, if st.held > 0 { 0.18 } else { 0.06 }));
    let tip = c + vec2(av.cos(), av.sin()) * (inner - 2.0);
    let base = c + vec2(av.cos(), av.sin()) * (inner * 0.35);
    p.line_segment([base, tip], kit::line((w * 0.6).max(2.0), if st.held > 0 { Color32::WHITE } else { theme::TEXT }));
    if o.mini {
        return;
    }
    let size = (label_h * 0.6).clamp(11.0, 20.0);
    let g = kit::fit_text(p, label, size, 10.0, r.width() - 10.0, theme::TEXT);
    p.galley(pos2(r.center().x - g.size().x / 2.0, r.bottom() - label_h + (label_h - g.size().y) / 2.0 - 2.0), g, theme::TEXT);
    // The value shows while turning, the message otherwise.
    let small = if st.held > 0 || caption_text.is_empty() { value.to_string() } else { caption_text.to_string() };
    // In the arc's opening at the bottom, clear of the pointer at any angle.
    let g = kit::fit_text(p, &small, (rad * 0.2).clamp(9.0, 15.0), 8.0, rad * 1.3, theme::MUTED);
    p.galley(pos2(c.x - g.size().x / 2.0, c.y + rad - g.size().y * 0.75), g, theme::MUTED);
}

fn xy(p: &Painter, r: Rect, c: &Control, color: Color32, st: &CtlState, o: Opts, names: (String, String)) {
    let cr = radius(r);
    p.rect(r, cr, theme::CARD, kit::line(1.0, if st.held > 0 { color } else { theme::LINE }), StrokeKind::Inside);
    let inner = r.shrink(if o.mini { 2.0 } else { 8.0 });
    for i in 1..4 {
        let t = i as f32 / 4.0;
        let x = egui::lerp(inner.left()..=inner.right(), t);
        let y = egui::lerp(inner.top()..=inner.bottom(), t);
        p.line_segment([pos2(x, inner.top()), pos2(x, inner.bottom())], kit::line(1.0, theme::LINE.gamma_multiply(0.5)));
        p.line_segment([pos2(inner.left(), y), pos2(inner.right(), y)], kit::line(1.0, theme::LINE.gamma_multiply(0.5)));
    }
    let dot = pos2(egui::lerp(inner.left()..=inner.right(), st.v[0]), egui::lerp(inner.bottom()..=inner.top(), st.v[1]));
    let line = kit::line(1.5, color.gamma_multiply(0.6));
    p.line_segment([pos2(dot.x, inner.top()), pos2(dot.x, inner.bottom())], line);
    p.line_segment([pos2(inner.left(), dot.y), pos2(inner.right(), dot.y)], line);
    let dr = if o.mini { 3.0 } else { (r.width().min(r.height()) * 0.06).clamp(10.0, 22.0) };
    if st.held > 0 && !o.mini {
        p.circle_filled(dot, dr * 1.9, color.gamma_multiply(0.18));
    }
    p.circle_filled(dot, dr, color);
    if o.mini {
        return;
    }
    p.text(inner.left_top() + vec2(6.0, 4.0), Align2::LEFT_TOP, &c.label, FontId::proportional(17.0), theme::TEXT);
    if o.show_midi {
        p.text(inner.left_bottom() + vec2(6.0, -4.0), Align2::LEFT_BOTTOM, format!("↔ {}   ↕ {}", names.0, names.1), FontId::proportional(12.0), theme::MUTED);
    }
}

fn text(p: &Painter, r: Rect, label: &str, color: Color32, size: TextSize, filled: bool, o: Opts) {
    let cr = radius(r);
    if filled {
        p.rect(r, cr, color.gamma_multiply(0.16), kit::line(1.0, color.gamma_multiply(0.55)), StrokeKind::Inside);
    }
    let base = match size {
        TextSize::Small => 0.18,
        TextSize::Medium => 0.3,
        TextSize::Large => 0.46,
    };
    let s = if o.mini { (r.height() * base).clamp(4.0, 12.0) } else { (r.height() * base).clamp(11.0, 72.0) };
    let g = kit::fit_text(p, label, s, if o.mini { 4.0 } else { 10.0 }, r.width() - 12.0, if filled { theme::TEXT } else { color });
    let fg = if filled { theme::TEXT } else { color };
    p.galley(r.center() - g.size() / 2.0, g, fg);
}

#[allow(clippy::too_many_arguments)]
fn tilt(p: &Painter, r: Rect, c: &Control, color: Color32, axis: TiltAxis, st: &CtlState, o: Opts, value: &str, target: &crate::model::Continuous) {
    let cr = radius(r);
    let on = st.on;
    p.rect(r, cr, if on { mix(theme::CARD, color, 0.16) } else { theme::CARD }, kit::line(if on { 2.0 } else { 1.0 }, if on { color } else { theme::LINE }), StrokeKind::Inside);
    let bar = Rect::from_min_max(pos2(r.left() + r.width() * 0.1, r.center().y + r.height() * 0.08), pos2(r.right() - r.width() * 0.1, r.center().y + r.height() * 0.08 + (r.height() * 0.1).clamp(3.0, 14.0)));
    p.rect_filled(bar, CornerRadius::same(4), theme::BG);
    let mid = bar.center().x;
    let x = egui::lerp(bar.left()..=bar.right(), st.v[0]);
    p.rect_filled(Rect::from_min_max(pos2(mid.min(x), bar.top()), pos2(mid.max(x), bar.bottom())), CornerRadius::same(4), if on { color } else { theme::MUTED });
    p.line_segment([pos2(mid, bar.top() - 4.0), pos2(mid, bar.bottom() + 4.0)], kit::line(1.0, theme::MUTED));
    if o.mini {
        return;
    }
    let size = (r.height() * 0.15).clamp(12.0, 26.0);
    let title = if c.label.is_empty() { "Tilt" } else { &c.label };
    let g = kit::fit_text(p, title, size, 10.0, r.width() - 70.0, theme::TEXT);
    p.galley(pos2(r.left() + 10.0, r.top() + 8.0), g, theme::TEXT);
    let badge = if on { "ON" } else { "OFF" };
    p.text(pos2(r.right() - 10.0, r.top() + 8.0 + size * 0.5), Align2::RIGHT_CENTER, badge, FontId::proportional((size * 0.8).max(11.0)), if on { color } else { theme::MUTED });
    let angle = st.angle - st.tilt_zero;
    let axis_name = if axis == TiltAxis::Pitch { "pitch" } else { "roll" };
    let detail = if on { format!("{angle:+.0}°  →  {value}") } else { format!("{axis_name} · {}", midi::describe_continuous(target)) };
    p.text(pos2(r.center().x, bar.bottom() + (r.bottom() - bar.bottom()) * 0.45), Align2::CENTER_CENTER, detail, FontId::proportional((size * 0.7).max(11.0)), theme::MUTED);
}

/// The player's face as the camera has it. Asleep: eyes closed. Looking for a face: a dashed
/// outline and searching eyes. Tracking: filled, and it does what the player does, like a mirror.
fn face(p: &Painter, r: Rect, m: &Motion, v: f32, sight: Sight, color: Color32) {
    let (c, s) = (r.center(), r.width().min(r.height()) / 2.0);
    let color = match sight {
        Sight::Asleep => theme::MUTED,
        Sight::Looking => theme::WARN,
        Sight::Tracking => color,
    };
    let pose = m.pose(v);
    let (turn, open) = match (sight, m.source) {
        (Sight::Tracking, Source::HeadTilt) => (-pose.to_radians(), 0.0),
        (Sight::Tracking, Source::Mouth) => (0.0, (pose / 0.7).clamp(0.0, 1.0)),
        _ => (0.0, 0.0),
    };
    let (sin, cos) = turn.sin_cos();
    let at = |x: f32, y: f32| c + vec2(x * cos - y * sin, x * sin + y * cos) * s;
    let line = kit::line((s * 0.09).max(1.0), color);
    let oval = |y: f32, w: f32, h: f32| -> Vec<Pos2> {
        (0..32).map(|i| (i as f32 / 16.0 * PI).sin_cos()).map(|(sin, cos)| at(cos * w, y + sin * h)).collect()
    };
    let mut head = oval(0.0, 0.76, 0.94);
    match sight {
        Sight::Asleep => {
            p.add(Shape::closed_line(head, line));
        }
        Sight::Looking => {
            // Only an open line needs its first point again: a closed one draws a stripe there.
            head.push(head[0]);
            p.extend(Shape::dashed_line(&head, line, s * 0.24, s * 0.18));
        }
        Sight::Tracking => {
            p.add(Shape::convex_polygon(head, color.gamma_multiply(0.3), line));
        }
    }
    let glance = if sight == Sight::Looking { p.ctx().input(|i| (i.time * 3.0).sin() as f32) * 0.16 } else { 0.0 };
    for x in [-0.3, 0.3] {
        if sight == Sight::Asleep {
            p.line_segment([at(x - 0.13, -0.16), at(x + 0.13, -0.16)], line);
        } else {
            p.circle_filled(at(x + glance, -0.18), (s * 0.1).max(1.0), color);
        }
    }
    p.add(Shape::closed_line(oval(0.42, 0.27, 0.02 + 0.28 * open), line));
}

/// A motion control: a wide one is a box with a bar, a tall one a slider.
#[allow(clippy::too_many_arguments)]
fn motion(p: &Painter, r: Rect, c: &Control, color: Color32, m: &Motion, st: &CtlState, o: Opts, value: &str, target: &Continuous) {
    let (on, blind) = (st.on, st.on && st.sight != Sight::Tracking);
    let tint = if blind { theme::WARN } else { color };
    let live = if on { tint } else { theme::MUTED };
    p.rect(r, radius(r), if on { mix(theme::CARD, tint, 0.16) } else { theme::CARD }, kit::line(if on { 2.0 } else { 1.0 }, if on { tint } else { theme::LINE }), StrokeKind::Inside);
    let tall = r.height() > r.width() * 1.3;
    let pad = (r.width().min(r.height()) * 0.1).clamp(2.0, 12.0);
    let inner = r.shrink(pad);
    let size = (r.width().min(r.height()) * 0.17).clamp(11.0, 24.0);
    // Where the face, the bar and the words go.
    let head = if tall { inner.width().min(inner.height() * 0.3) } else { inner.height().min(inner.width() * 0.32) };
    let words = if o.mini { 0.0 } else { size * 1.35 };
    let (at, bar) = if tall {
        let at = Rect::from_center_size(pos2(inner.center().x, inner.top() + words + head / 2.0), vec2(head, head));
        let w = (inner.width() * 0.45).min(60.0);
        let top = at.bottom() + pad;
        (at, Rect::from_min_max(pos2(inner.center().x - w / 2.0, top), pos2(inner.center().x + w / 2.0, (inner.bottom() - words).max(top + 1.0))))
    } else {
        let at = Rect::from_center_size(pos2(inner.left() + head / 2.0, inner.center().y), vec2(head, head));
        let h = (r.height() * 0.13).clamp(3.0, 18.0);
        (at, Rect::from_min_size(pos2(at.right() + pad, inner.center().y - h / 2.0), vec2((inner.right() - at.right() - pad).max(1.0), h)))
    };
    let v = st.v[0];
    face(p, at.shrink(head * 0.06), m, v, st.sight, color);
    let round = CornerRadius::same((bar.width().min(bar.height()) * 0.3).clamp(1.0, 8.0) as u8);
    p.rect_filled(bar, round, theme::BG);
    let filled = if tall {
        Rect::from_min_max(pos2(bar.left(), egui::lerp(bar.bottom()..=bar.top(), v)), bar.max)
    } else {
        Rect::from_min_max(bar.min, pos2(egui::lerp(bar.left()..=bar.right(), v), bar.bottom()))
    };
    p.rect_filled(filled, round, live);
    if o.mini {
        return;
    }
    let title = if c.label.is_empty() { source_name(m.source) } else { &c.label };
    let badge = match (on, blind) {
        (_, true) => "NO FACE",
        (true, _) => "ON",
        _ => "OFF",
    };
    if tall {
        let g = kit::fit_text(p, title, size, 9.0, inner.width(), theme::TEXT);
        p.galley(pos2(r.center().x - g.size().x / 2.0, inner.top()), g, theme::TEXT);
        let g = kit::fit_text(p, if on && !blind { value } else { badge }, size, 9.0, inner.width(), live);
        p.galley(pos2(r.center().x - g.size().x / 2.0, inner.bottom() - g.size().y), g, live);
        return;
    }
    let b = kit::fit_text(p, badge, size * 0.8, 9.0, bar.width() * 0.45, live);
    let badge_w = b.size().x;
    let beside = (bar.width() - badge_w - 6.0).max(10.0);
    let mut g = kit::fit_text(p, title, size, 9.0, beside, theme::TEXT);
    if g.size().x <= beside {
        p.galley(pos2(inner.right() - badge_w, inner.top()), b, live);
    } else {
        // Too small for both: the face and the colours say on or off already.
        g = kit::fit_text(p, title, size, 9.0, bar.width(), theme::TEXT);
    }
    p.galley(pos2(bar.left(), inner.top()), g, theme::TEXT);
    if inner.bottom() - bar.bottom() < size {
        return;
    }
    let detail = if blind {
        "Can't see your face".to_string()
    } else if on {
        value.to_string()
    } else if o.show_midi {
        format!("{} · tap to switch on", midi::describe_continuous(target))
    } else {
        "Tap to switch on".to_string()
    };
    let fg = if on { theme::TEXT } else { theme::MUTED };
    let mut g = kit::fit_text(p, &detail, if on && !blind { size } else { size * 0.75 }, 9.0, bar.width(), fg);
    if g.size().x > bar.width() {
        let short = if blind { "No face".to_string() } else if on || o.show_midi { midi::describe_continuous(target) } else { "Tap".to_string() };
        g = kit::fit_text(p, if on && !blind { value } else { &short }, size * 0.75, 9.0, bar.width(), fg);
    }
    p.galley(pos2(bar.left(), inner.bottom() - g.size().y), g, fg);
}

/// A layout page drawn small, for the layout list.
pub fn preview(p: &Painter, area: Rect, controls: &[Control], now: Instant) {
    p.rect_filled(area, CornerRadius::same(8), theme::BG);
    let o = Opts { show_midi: false, now, mini: true, current_page: 0 };
    for c in controls {
        let r = Rect::from_min_size(pos2(area.left() + c.rect.x * area.width(), area.top() + c.rect.y * area.height()), vec2(c.rect.w * area.width(), c.rect.h * area.height()));
        control(p, r.shrink(0.5), c, &CtlState::default(), o);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every way the face can be drawn stays inside its box: no stray lines from the outline.
    #[test]
    fn the_face_has_no_stripes() {
        let ctx = egui::Context::default();
        let r = Rect::from_center_size(pos2(217.3, 143.7), vec2(48.0, 48.0));
        for source in [Source::Mouth, Source::HeadTilt] {
            let m = Motion::new(source);
            for sight in [Sight::Asleep, Sight::Looking, Sight::Tracking] {
                for i in 0..=100 {
                    let out = ctx.run(Default::default(), |ctx| face(&ctx.debug_painter(), r, &m, i as f32 / 100.0, sight, Color32::RED));
                    for shape in ctx.tessellate(out.shapes, 2.0) {
                        let egui::epaint::Primitive::Mesh(mesh) = shape.primitive else { continue };
                        for v in mesh.vertices {
                            let far = (v.pos - r.center()).length();
                            assert!(far <= 26.0, "{source:?} {sight:?} at {i}%: {far} from the middle");
                        }
                    }
                }
            }
        }
    }
}
