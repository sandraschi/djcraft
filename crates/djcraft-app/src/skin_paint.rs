#![forbid(unsafe_code)]
//! Drawing skin art by code: an image that regions are filled into by a function of the
//! position, sampled several times per pixel for smooth edges.

use egui::{Color32, ColorImage};

/// Straight (not premultiplied) red, green, blue, alpha in 0..1.
pub(crate) type Rgba = [f32; 4];
pub(crate) const CLEAR: Rgba = [0.0; 4];

pub(crate) fn grey(value: f32) -> Rgba {
    [value, value, value, 1.0]
}

/// The colour `0xRRGGBB`, opaque.
pub(crate) fn rgb(hex: u32) -> Rgba {
    let part = |shift: u32| ((hex >> shift) & 0xFF) as f32 / 255.0;
    [part(16), part(8), part(0), 1.0]
}

/// The colour `0xRRGGBB` for the colours of a skin.
pub(crate) fn colour32(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// `colour` with its brightness multiplied by `factor`; alpha stays.
pub(crate) fn lit(colour: Rgba, factor: f32) -> Rgba {
    [
        colour[0] * factor,
        colour[1] * factor,
        colour[2] * factor,
        colour[3],
    ]
}

/// From `a` (at 0) to `b` (at 1).
pub(crate) fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// Distance to the edge of a rounded rectangle that fills `w` x `h` except for `inset`
/// pixels on every side: negative inside, positive outside.
pub(crate) fn round_box(x: f32, y: f32, w: f32, h: f32, inset: f32, radius: f32) -> f32 {
    let qx = (x - w / 2.0).abs() - (w / 2.0 - inset - radius);
    let qy = (y - h / 2.0).abs() - (h / 2.0 - inset - radius);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius
}

/// An image under construction.
pub(crate) struct Canvas {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

impl Canvas {
    /// A fully clear image.
    pub(crate) fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            rgba: vec![0; width * height * 4],
        }
    }

    /// Fills `region` (`[x, y, width, height]`): `shade` gets the position in pixels from
    /// the top left of the region and is sampled 4 x 4 times per pixel. Parts of the region
    /// outside the image are left out.
    pub(crate) fn fill(&mut self, region: [u32; 4], shade: impl Fn(f32, f32) -> Rgba) {
        const GRID: usize = 4;
        let [left, top, width, height] = region.map(|v| v as usize);
        for py in 0..height.min(self.height.saturating_sub(top)) {
            for px in 0..width.min(self.width.saturating_sub(left)) {
                let mut sum = [0.0_f32; 4];
                for sy in 0..GRID {
                    for sx in 0..GRID {
                        let x = px as f32 + (sx as f32 + 0.5) / GRID as f32;
                        let y = py as f32 + (sy as f32 + 0.5) / GRID as f32;
                        let [r, g, b, a] = shade(x, y);
                        sum[0] += r * a;
                        sum[1] += g * a;
                        sum[2] += b * a;
                        sum[3] += a;
                    }
                }
                let to_byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                let pixel = if sum[3] <= 0.0 {
                    [0, 0, 0, 0]
                } else {
                    [
                        to_byte(sum[0] / sum[3]),
                        to_byte(sum[1] / sum[3]),
                        to_byte(sum[2] / sum[3]),
                        to_byte(sum[3] / (GRID * GRID) as f32),
                    ]
                };
                let at = ((top + py) * self.width + left + px) * 4;
                self.rgba[at..at + 4].copy_from_slice(&pixel);
            }
        }
    }

    /// Fills a square `region` with a shape given in radii from its centre (-1..1).
    pub(crate) fn fill_round(&mut self, region: [u32; 4], shade: impl Fn(f32, f32) -> Rgba) {
        let half = region[2] as f32 / 2.0;
        self.fill(region, |x, y| shade((x - half) / half, (y - half) / half));
    }

    pub(crate) fn into_image(self) -> ColorImage {
        ColorImage::from_rgba_unmultiplied([self.width, self.height], &self.rgba)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filled_region_has_smooth_edges_and_leaves_the_rest_clear() {
        let mut canvas = Canvas::new(16, 8);
        // The left half of the region, cut in the middle of a pixel column.
        canvas.fill(
            [4, 2, 8, 4],
            |x, _| if x < 2.5 { rgb(0xFF8000) } else { CLEAR },
        );
        let image = canvas.into_image();
        let at = |x: usize, y: usize| image.pixels[y * 16 + x].to_srgba_unmultiplied();
        assert_eq!(at(4, 2), [255, 128, 0, 255]);
        // Half covered: the colour stays, the alpha halves.
        assert_eq!(at(6, 3), [255, 128, 0, 128]);
        assert_eq!(at(7, 3)[3], 0);
        assert_eq!(at(3, 2)[3], 0);
        assert_eq!(at(4, 6)[3], 0);
    }

    #[test]
    fn a_region_that_sticks_out_of_the_image_is_cut() {
        let mut canvas = Canvas::new(8, 8);
        canvas.fill([6, 6, 10, 10], |_, _| grey(1.0));
        let image = canvas.into_image();
        assert_eq!(image.pixels[7 * 8 + 7], Color32::WHITE);
        assert_eq!(image.pixels[5 * 8 + 5].a(), 0);
    }

    #[test]
    fn round_box_is_negative_inside_and_zero_on_the_edge() {
        assert!(round_box(10.0, 10.0, 20.0, 20.0, 2.0, 4.0) < 0.0);
        assert!(round_box(1.0, 10.0, 20.0, 20.0, 2.0, 4.0) > 0.0);
        assert!(round_box(2.0, 10.0, 20.0, 20.0, 2.0, 4.0).abs() < 1e-4);
    }
}
