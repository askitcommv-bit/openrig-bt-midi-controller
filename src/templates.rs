//! Built-in layouts to start from. The first is what a fresh install opens with: four big
//! switches sending CC 20-23 (OpenRig's default footswitch mapping), plus a second page and
//! placeable bottom page blocks on the grid.

use crate::model::*;

pub struct Template {
    pub name: &'static str,
    pub about: &'static str,
    pub build: fn() -> Layout,
}

pub const ALL: &[Template] = &[
    Template { name: "Footswitch", about: "Two pages of four big switches (CC 20-23, CC 24-27) with bottom page blocks", build: footswitch },
    Template { name: "Footswitch + expression", about: "Switches & expression slider on Page 1, FX toggles, XY pad & tilt on Page 2", build: footswitch_expression },
    Template { name: "Preset grid", about: "Two banks of 16 program changes (1-32) with bottom page blocks", build: preset_grid },
    Template { name: "Mixer", about: "Two pages of 8 channel faders & mutes (Ch 1-8, Ch 9-16)", build: mixer },
    Template { name: "Knob bank", about: "Two banks of 8 knobs & 4 toggles (CC 70-89)", build: knob_bank },
    Template { name: "Performance", about: "XY pad, tilt & drum pads on Page 1; 8 program changes on Page 2", build: performance },
    Template { name: "Blank", about: "An empty landscape page", build: blank },
];

#[allow(clippy::too_many_arguments)] // one positional line per control reads best in the templates
fn ctl(id: u32, x: f32, y: f32, w: f32, h: f32, label: &str, color: Rgb, kind: Kind) -> Control {
    Control { id, rect: NRect::new(x, y, w, h), label: label.into(), color, kind }
}

fn cc_pad(cc: u8, mode: PadMode) -> Kind {
    Kind::Pad { mode, action: PadAction::Cc { channel: 1, cc, on: 127, off: 0 } }
}

fn cc(channel: u8, cc: u8) -> Continuous {
    Continuous::Cc { channel, cc, hires: false }
}

fn page_btn(id: u32, x: f32, y: f32, w: f32, h: f32, label: &str, target: PageTarget) -> Control {
    ctl(id, x, y, w, h, label, palette::SILVER, Kind::Pad { mode: PadMode::Momentary, action: PadAction::Page { target } })
}

/// Placeable Previous / Next page blocks along the bottom edge of a page (normal grid controls
/// users can move, resize, rename, or remove in Edit mode).
fn push_page_nav(controls: &mut Vec<Control>, prev_id: u32, next_id: u32, g: f32, y: f32, h: f32, w: f32) {
    controls.push(page_btn(prev_id, g, y, w, h, "← Prev", PageTarget::Previous));
    controls.push(page_btn(next_id, 1.0 - g - w, y, w, h, "Next →", PageTarget::Next));
}

fn layout(name: &str, orientation: Orientation, pages: Vec<Page>) -> Layout {
    let mut l = Layout { id: new_layout_id(), name: name.into(), orientation, grid: 24, pages };
    l.sanitize();
    l
}

fn page(name: &str, controls: Vec<Control>) -> Page {
    Page { name: name.into(), controls }
}

const SWITCH_COLORS: [Rgb; 4] = [palette::CYAN, palette::AMBER, palette::GREEN, palette::MAGENTA];

pub fn footswitch() -> Layout {
    let g = 0.025;
    let w = (1.0 - 5.0 * g) / 4.0;
    let mut p1: Vec<Control> = (0..4)
        .map(|i| {
            let label = ["A", "B", "C", "D"][i];
            ctl(i as u32 + 1, g + i as f32 * (w + g), 0.04, w, 0.77, label, SWITCH_COLORS[i], cc_pad(20 + i as u8, PadMode::Momentary))
        })
        .collect();
    push_page_nav(&mut p1, 5, 6, g, 0.84, 0.13, w);

    let mut p2: Vec<Control> = (0..4)
        .map(|i| {
            let label = ["E", "F", "G", "H"][i];
            ctl(10 + i as u32, g + i as f32 * (w + g), 0.04, w, 0.77, label, SWITCH_COLORS[i], cc_pad(24 + i as u8, PadMode::Momentary))
        })
        .collect();
    push_page_nav(&mut p2, 14, 15, g, 0.84, 0.13, w);

    layout("Footswitch", Orientation::Landscape, vec![page("Switches 1", p1), page("Switches 2", p2)])
}

pub fn footswitch_expression() -> Layout {
    let g = 0.02;
    let main_h = 0.80;
    let pad_area = 0.82;
    let w = (pad_area - 4.0 * g) / 4.0;
    let h = (main_h - 3.0 * g) / 2.0;
    let mut p1 = Vec::new();
    for row in 0..2 {
        for (col, &color) in SWITCH_COLORS.iter().enumerate() {
            let i = row * 4 + col;
            p1.push(ctl(
                i as u32 + 1,
                g + col as f32 * (w + g),
                g + row as f32 * (h + g),
                w,
                h,
                &((b'A' + i as u8) as char).to_string(),
                color,
                cc_pad(20 + i as u8, if row == 0 { PadMode::Momentary } else { PadMode::Toggle }),
            ));
        }
    }
    let fx = g + 4.0 * (w + g);
    p1.push(ctl(9, fx, g, 1.0 - fx - g, main_h - 2.0 * g, "Expression", palette::VIOLET, Kind::Fader {
        target: cc(1, 11),
        range: Range::new(0, 127),
        spring: Spring::Off,
    }));
    push_page_nav(&mut p1, 10, 11, g, 0.84, 0.13, 0.22);

    let mut p2 = vec![
        ctl(20, g, g, 0.46, main_h - 2.0 * g, "XY FX", palette::VIOLET, Kind::Xy {
            x: cc(1, 1),
            x_range: Range::new(0, 127),
            y: cc(1, 74),
            y_range: Range::new(0, 127),
            spring: Spring::Off,
        }),
        ctl(21, 0.50, g, 0.48, 0.28, "IMU Tilt", palette::TEAL, Kind::Tilt {
            axis: TiltAxis::Pitch,
            target: cc(1, 11),
            range: Range::new(0, 127),
            span_deg: 50.0,
        }),
    ];
    for i in 0..4u8 {
        let (r, c) = (f32::from(i / 2), f32::from(i % 2));
        p2.push(ctl(
            22 + u32::from(i),
            0.50 + c * 0.25,
            0.33 + r * 0.24,
            0.23,
            0.21,
            &format!("FX {}", i + 1),
            SWITCH_COLORS[usize::from(i)],
            cc_pad(28 + i, PadMode::Toggle),
        ));
    }
    push_page_nav(&mut p2, 26, 27, g, 0.84, 0.13, 0.22);

    layout("Footswitch + expression", Orientation::Landscape, vec![page("Switches", p1), page("FX & XY", p2)])
}

pub fn preset_grid() -> Layout {
    let g = 0.02;
    let (cols, rows) = (4, 4);
    let main_h = 0.84;
    let w = (1.0 - (cols as f32 + 1.0) * g) / cols as f32;
    let h = (main_h - (rows as f32 + 1.0) * g) / rows as f32;

    let build_bank = |base_id: u32, base_prog: u8| {
        let mut controls = Vec::new();
        for i in 0..cols * rows {
            let (r, c) = (i / cols, i % cols);
            let prog = base_prog + i as u8;
            controls.push(ctl(
                base_id + i as u32,
                g + c as f32 * (w + g),
                g + r as f32 * (h + g),
                w,
                h,
                &format!("{}", prog + 1),
                palette::ALL[(r * 3) % palette::ALL.len()].0,
                Kind::Pad { mode: PadMode::Momentary, action: PadAction::Program { channel: 1, program: prog, bank: None } },
            ));
        }
        push_page_nav(&mut controls, base_id + 16, base_id + 17, g, 0.86, 0.11, 0.45);
        controls
    };

    layout(
        "Preset grid",
        Orientation::Portrait,
        vec![page("Bank 1", build_bank(1, 0)), page("Bank 2", build_bank(30, 16))],
    )
}

pub fn mixer() -> Layout {
    let g = 0.015;
    let w = (1.0 - 9.0 * g) / 8.0;
    let build_bank = |base_id: u32, ch_start: u8| {
        let mut controls = Vec::new();
        for i in 0..8u8 {
            let ch = ch_start + i;
            let x = g + f32::from(i) * (w + g);
            let color = palette::ALL[usize::from(i) % palette::ALL.len()].0;
            controls.push(ctl(base_id + u32::from(i) * 2, x, g, w, 0.63, &format!("Ch {ch}"), color, Kind::Fader {
                target: cc(ch, 7),
                range: Range::new(0, 127),
                spring: Spring::Off,
            }));
            controls.push(ctl(base_id + u32::from(i) * 2 + 1, x, 0.66, w, 0.16, "Mute", palette::RED, Kind::Pad {
                mode: PadMode::Toggle,
                action: PadAction::Cc { channel: ch, cc: 9, on: 127, off: 0 },
            }));
        }
        push_page_nav(&mut controls, base_id + 20, base_id + 21, g, 0.85, 0.12, 0.22);
        controls
    };
    layout("Mixer", Orientation::Landscape, vec![page("Ch 1-8", build_bank(1, 1)), page("Ch 9-16", build_bank(30, 9))])
}

pub fn knob_bank() -> Layout {
    let g = 0.02;
    let w = (1.0 - 5.0 * g) / 4.0;
    let h = 0.26;
    let build_bank = |base_id: u32, knob_cc: u8, toggle_cc: u8| {
        let mut controls = Vec::new();
        for i in 0..8u8 {
            let (r, c) = (f32::from(i / 4), f32::from(i % 4));
            controls.push(ctl(base_id + u32::from(i), g + c * (w + g), g + r * (h + g), w, h, &format!("Knob {}", i + 1), palette::ALL[usize::from(i)].0, Kind::Knob {
                target: cc(1, knob_cc + i),
                range: Range::new(0, 127),
            }));
        }
        let py = g + 2.0 * (h + g);
        for i in 0..4u8 {
            controls.push(ctl(base_id + 8 + u32::from(i), g + f32::from(i) * (w + g), py, w, 0.23, &format!("Toggle {}", i + 1), SWITCH_COLORS[usize::from(i)], cc_pad(toggle_cc + i, PadMode::Toggle)));
        }
        push_page_nav(&mut controls, base_id + 12, base_id + 13, g, 0.85, 0.12, 0.22);
        controls
    };
    layout(
        "Knob bank",
        Orientation::Landscape,
        vec![page("Bank 1", build_bank(1, 70, 80)), page("Bank 2", build_bank(30, 78, 86))],
    )
}

pub fn performance() -> Layout {
    let g = 0.02;
    let main_h = 0.80;
    let mut a = vec![
        ctl(1, g, g, 0.48, main_h - 2.0 * g, "Mod / Cutoff", palette::VIOLET, Kind::Xy {
            x: cc(1, 1),
            x_range: Range::new(0, 127),
            y: cc(1, 74),
            y_range: Range::new(0, 127),
            spring: Spring::Off,
        }),
        ctl(2, 0.52, g, 0.46, 0.25, "Tilt", palette::TEAL, Kind::Tilt {
            axis: TiltAxis::Pitch,
            target: cc(1, 11),
            range: Range::new(0, 127),
            span_deg: 50.0,
        }),
    ];
    let notes = [(36, "Kick"), (38, "Snare"), (42, "Hat"), (46, "Open hat")];
    for (i, (n, name)) in notes.iter().enumerate() {
        let (r, c) = ((i / 2) as f32, (i % 2) as f32);
        a.push(ctl(4 + i as u32, 0.52 + c * 0.24, 0.30 + r * 0.26, 0.22, 0.23, name, SWITCH_COLORS[i], Kind::Pad {
            mode: PadMode::Momentary,
            action: PadAction::Note { channel: 10, note: *n, velocity: 110 },
        }));
    }
    push_page_nav(&mut a, 10, 11, g, 0.84, 0.13, 0.22);

    let mut b = Vec::new();
    for i in 0..8u8 {
        let (r, c) = (f32::from(i / 4), f32::from(i % 4));
        b.push(ctl(21 + u32::from(i), g + c * 0.245, g + r * 0.40, 0.225, 0.36, &format!("Preset {}", i + 1), palette::ALL[usize::from(i) + 2].0, Kind::Pad {
            mode: PadMode::Momentary,
            action: PadAction::Program { channel: 1, program: i, bank: None },
        }));
    }
    push_page_nav(&mut b, 30, 31, g, 0.84, 0.13, 0.22);
    layout("Performance", Orientation::Landscape, vec![page("Play", a), page("Presets", b)])
}

pub fn blank() -> Layout {
    layout("Blank", Orientation::Landscape, vec![page("", Vec::new())])
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_template_is_valid_and_inside_the_area() {
        for t in super::ALL {
            let l = (t.build)();
            let mut fixed = l.clone();
            fixed.sanitize();
            assert_eq!(fixed, l, "{} changes when sanitized", t.name);
            for c in l.controls() {
                assert!(c.rect.x + c.rect.w <= 1.0 + 1e-4 && c.rect.y + c.rect.h <= 1.0 + 1e-4, "{}: {} outside", t.name, c.label);
            }
        }
    }

    #[test]
    fn the_default_sends_cc_20_to_23() {
        use crate::model::*;
        let l = super::footswitch();
        assert_eq!(l.pages.len(), 2);
        let p1_ccs: Vec<u8> = l.pages[0].controls.iter().filter_map(|c| match c.kind {
            Kind::Pad { action: PadAction::Cc { cc, .. }, .. } => Some(cc),
            _ => None,
        }).collect();
        assert_eq!(p1_ccs, vec![20, 21, 22, 23]);
        let has_page_buttons = l.pages[0].controls.iter().any(|c| matches!(c.kind, Kind::Pad { action: PadAction::Page { .. }, .. }));
        assert!(has_page_buttons, "default template should include placeable page buttons");
    }
}
