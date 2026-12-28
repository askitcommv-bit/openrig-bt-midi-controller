//! Camera pictures as the face models want them: a square cut out at any angle, as RGB.

/// One camera picture in the YUV 4:2:0 layout phones deliver (`YUV_420_888`), full-range BT.601.
#[derive(Debug, Clone, Copy)]
pub struct Yuv<'a> {
    pub width: usize,
    pub height: usize,
    pub y: &'a [u8],
    pub y_stride: usize,
    pub u: &'a [u8],
    pub v: &'a [u8],
    pub uv_stride: usize,
    /// Bytes from one U (or V) sample to the next: 1 when planar, 2 when interleaved.
    pub uv_step: usize,
}

/// A square on the picture, in its pixels. `angle` (radians, clockwise on screen) is the
/// direction the square's own left-to-right runs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Square {
    pub centre: [f32; 2],
    pub side: f32,
    pub angle: f32,
}

impl Square {
    /// Where a point of the square (0..1 across and down) lies on the picture.
    pub fn to_picture(&self, [u, v]: [f32; 2]) -> [f32; 2] {
        let (sin, cos) = self.angle.sin_cos();
        let (dx, dy) = ((u - 0.5) * self.side, (v - 0.5) * self.side);
        [self.centre[0] + dx * cos - dy * sin, self.centre[1] + dx * sin + dy * cos]
    }
}

/// What lies outside the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outside {
    Black,
    /// The nearest pixel again.
    Stretch,
}

impl Yuv<'_> {
    /// Cuts out `square` as `size` x `size` RGB floats, colours scaled to `low..=high`.
    pub fn cut(&self, square: &Square, size: usize, outside: Outside, [low, high]: [f32; 2], out: &mut Vec<f32>) {
        out.clear();
        out.reserve(size * size * 3);
        let gain = (high - low) / 255.0;
        let step = 1.0 / size as f32;
        let at = |u: f32, v: f32| square.to_picture([u, v]);
        let first = at(0.5 * step, 0.5 * step);
        let (right, down) = (at(1.5 * step, 0.5 * step), at(0.5 * step, 1.5 * step));
        let (right, down) = ([right[0] - first[0], right[1] - first[1]], [down[0] - first[0], down[1] - first[1]]);
        for row in 0..size {
            for col in 0..size {
                let (c, r) = (col as f32, row as f32);
                let x = first[0] + c * right[0] + r * down[0];
                let y = first[1] + c * right[1] + r * down[1];
                let inside = x >= 0.0 && y >= 0.0 && x < self.width as f32 && y < self.height as f32;
                if outside == Outside::Black && !inside {
                    out.extend([low; 3]);
                } else {
                    out.extend(self.rgb(x, y).map(|c| low + gain * c));
                }
            }
        }
    }

    /// The colour at a point (pixel centres at .5), 0..255.
    fn rgb(&self, x: f32, y: f32) -> [f32; 3] {
        let luma = self.luma(x, y);
        let (cw, ch) = (self.width.div_ceil(2), self.height.div_ceil(2));
        let (cx, cy) = ((x / 2.0).clamp(0.0, cw as f32 - 1.0) as usize, (y / 2.0).clamp(0.0, ch as f32 - 1.0) as usize);
        let i = cy * self.uv_stride + cx * self.uv_step;
        let chroma = |plane: &[u8]| f32::from(plane.get(i).copied().unwrap_or(128)) - 128.0;
        let (u, v) = (chroma(self.u), chroma(self.v));
        [luma + 1.402 * v, luma - 0.344_136 * u - 0.714_136 * v, luma + 1.772 * u].map(|c| c.clamp(0.0, 255.0))
    }

    /// The brightness at a point, blended from the four pixels around it.
    fn luma(&self, x: f32, y: f32) -> f32 {
        let x = (x - 0.5).clamp(0.0, self.width as f32 - 1.0);
        let y = (y - 0.5).clamp(0.0, self.height as f32 - 1.0);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let p = |x: usize, y: usize| f32::from(self.y.get(y * self.y_stride + x).copied().unwrap_or(0));
        let top = p(x0, y0) + fx * (p(x1, y0) - p(x0, y0));
        let bottom = p(x0, y1) + fx * (p(x1, y1) - p(x0, y1));
        top + fy * (bottom - top)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    /// 4 x 4, brighter to the right, padded rows, interleaved grey chroma.
    fn reds(square: &Square, size: usize, outside: Outside) -> Vec<f32> {
        let y: Vec<u8> = (0..4).flat_map(|_| [0, 60, 120, 180, 255, 255]).collect();
        let uv = [128; 16];
        let p = Yuv { width: 4, height: 4, y: &y, y_stride: 6, u: &uv, v: &uv[1..], uv_stride: 4, uv_step: 2 };
        let mut out = Vec::new();
        p.cut(square, size, outside, [0.0, 255.0], &mut out);
        out.chunks(3).map(|p| p[0].round()).collect()
    }

    #[test]
    fn the_whole_picture_comes_out_as_it_is() {
        let all = Square { centre: [2.0, 2.0], side: 4.0, angle: 0.0 };
        assert_eq!(reds(&all, 4, Outside::Stretch)[..4], [0.0, 60.0, 120.0, 180.0]);
    }

    #[test]
    fn a_quarter_turn_reads_downwards() {
        // Left-to-right of the square runs down the picture: brightness then falls with each row.
        let turned = Square { centre: [2.0, 2.0], side: 4.0, angle: FRAC_PI_2 };
        let out = reds(&turned, 4, Outside::Stretch);
        assert_eq!([out[0], out[4], out[8], out[12]], [180.0, 120.0, 60.0, 0.0]);
        assert_eq!(out[0], out[3]);
    }

    #[test]
    fn outside_is_black_or_stretched() {
        let wide = Square { centre: [2.0, 2.0], side: 8.0, angle: 0.0 };
        let last = |o| reds(&wide, 8, o)[4 * 8 + 7];
        assert_eq!(last(Outside::Black), 0.0);
        assert_eq!(last(Outside::Stretch), 180.0);
    }

    #[test]
    fn colours_come_back() {
        let (y, u, v) = ([76; 16], [85; 4], [255; 4]); // pure red
        let p = Yuv { width: 4, height: 4, y: &y, y_stride: 4, u: &u, v: &v, uv_stride: 2, uv_step: 1 };
        let [r, g, b] = p.rgb(2.0, 2.0);
        assert!(r > 252.0 && g < 3.0 && b < 3.0, "{r} {g} {b}");
    }
}
