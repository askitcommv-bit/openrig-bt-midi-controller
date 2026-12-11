//! The part of the window the system leaves free (Android's status and navigation bars, a display
//! cutout), as egui's screen rectangle.

use eframe::egui::{pos2, Rect};

/// `screen` (points, the whole window) narrowed to `content_px` (`[left, top, right, bottom]` in
/// physical pixels, Android's content rectangle) at `pixels_per_point`.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn content_screen_rect(screen: Rect, content_px: [i32; 4], pixels_per_point: f32) -> Option<Rect> {
    let [l, t, r, b] = content_px;
    if r <= l || b <= t || !(pixels_per_point.is_finite() && pixels_per_point > 0.0) {
        return None;
    }
    let ppp = pixels_per_point;
    let free = Rect::from_min_max(pos2(l as f32 / ppp, t as f32 / ppp), pos2(r as f32 / ppp, b as f32 / ppp))
        .intersect(screen);
    if free.width() < 1.0 || free.height() < 1.0 {
        return None;
    }
    let same = (free.min - screen.min).length() < 0.5 && (free.max - screen.max).length() < 0.5;
    (!same).then_some(free)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(1000.0, 600.0) };

    #[test]
    fn bars_on_any_side_are_cut_off_in_points() {
        let free = content_screen_rect(SCREEN, [90, 48, 2000, 1084], 2.0).unwrap();
        assert_eq!(free, Rect::from_min_max(pos2(45.0, 24.0), pos2(1000.0, 542.0)));
    }

    #[test]
    fn unknown_empty_or_full_content_changes_nothing() {
        assert_eq!(content_screen_rect(SCREEN, [0, 0, 0, 0], 2.0), None);
        assert_eq!(content_screen_rect(SCREEN, [10, 10, 5, 5], 2.0), None);
        assert_eq!(content_screen_rect(SCREEN, [0, 0, 2000, 1200], 2.0), None);
        assert_eq!(content_screen_rect(SCREEN, [0, 0, 2000, 1200], 0.0), None);
    }
}
