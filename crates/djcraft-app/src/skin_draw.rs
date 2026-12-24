#![forbid(unsafe_code)]
//! What a skin with images gives the controls, and how it is drawn: plain pieces, pieces
//! turned around their centre, and nine-slice pieces that stretch without smearing their
//! borders. Read from files by `skin_art`.

use egui::{pos2, vec2, Color32, Mesh, Painter, Pos2, Rect, Shape, TextureId, Vec2};

/// Images a skin paints controls with. A control whose entry is `None` paints its shapes.
#[derive(Debug, Clone, Copy, Default)]
pub struct SkinArt {
    /// The atlas all regions below lie in.
    pub texture: TextureId,
    pub knob: Option<KnobArt>,
    pub fader: Option<SlideArt>,
    pub crossfader: Option<SlideArt>,
    pub pad: Option<PadArt>,
    pub platter: Option<PlatterArt>,
    pub card: Option<Sliced>,
    /// The card plate is repeated at its own size instead of stretched.
    pub card_tile: bool,
    pub button: Option<ButtonArt>,
}

/// A rotary knob: `body` stays still, `pointer` turns with the value. Both are regions in
/// texture coordinates.
#[derive(Debug, Clone, Copy)]
pub struct KnobArt {
    pub body: Rect,
    pub pointer: Rect,
}

/// A region drawn at its own size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    pub uv: Rect,
    /// Size in points at 100% zoom.
    pub size: Vec2,
}

/// A region that stretches: its four borders keep their size, the middle fills the rest.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sliced {
    pub uv: Rect,
    /// Size in points at 100% zoom.
    pub size: Vec2,
    /// Left, top, right, bottom border in points.
    pub border: [f32; 4],
}

/// A fader or the crossfader: a track that stretches along its travel and a cap.
#[derive(Debug, Clone, Copy)]
pub struct SlideArt {
    pub track: Sliced,
    pub cap: Piece,
}

/// A performance pad. The image is multiplied by the colour of the pad, so it is drawn in
/// greys: white becomes the full pad colour.
#[derive(Debug, Clone, Copy)]
pub struct PadArt {
    pub off: Sliced,
    pub on: Sliced,
    pub hover: Option<Sliced>,
    pub pressed: Option<Sliced>,
}

/// A console button. `off`, `hover` and `pressed` are drawn as painted; `on` is in greys
/// and is multiplied by the colour of the lit button.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ButtonArt {
    pub off: Sliced,
    pub on: Sliced,
    pub hover: Option<Sliced>,
    pub pressed: Option<Sliced>,
}

/// A jog platter: `disc` turns with the record, `overlay` lies still on top of it.
#[derive(Debug, Clone, Copy)]
pub struct PlatterArt {
    pub disc: Rect,
    pub overlay: Option<Rect>,
}

/// The screen and texture rectangles a nine-slice piece is made of when it fills `rect`.
/// Borders shrink together when `rect` is smaller than they are; empty parts are left out.
pub fn slice_quads(rect: Rect, art: &Sliced) -> Vec<(Rect, Rect)> {
    cells(rect, art)
        .into_iter()
        .map(|(_, _, screen, uv)| (screen, uv))
        .collect()
}

/// The parts of a nine-slice piece with their column and row (0, 1 or 2).
fn cells(rect: Rect, art: &Sliced) -> Vec<(usize, usize, Rect, Rect)> {
    let [left, top, right, bottom] = art.border;
    let fit = |a: f32, b: f32, room: f32| {
        let sum = a + b;
        if sum > room && sum > 0.0 {
            (a * room / sum, b * room / sum)
        } else {
            (a, b)
        }
    };
    let (dl, dr) = fit(left, right, rect.width());
    let (dt, db) = fit(top, bottom, rect.height());
    let per_point = vec2(
        art.uv.width() / art.size.x.max(f32::EPSILON),
        art.uv.height() / art.size.y.max(f32::EPSILON),
    );
    let xs = [
        rect.left(),
        rect.left() + dl,
        rect.right() - dr,
        rect.right(),
    ];
    let ys = [
        rect.top(),
        rect.top() + dt,
        rect.bottom() - db,
        rect.bottom(),
    ];
    let us = [
        art.uv.left(),
        art.uv.left() + left * per_point.x,
        art.uv.right() - right * per_point.x,
        art.uv.right(),
    ];
    let vs = [
        art.uv.top(),
        art.uv.top() + top * per_point.y,
        art.uv.bottom() - bottom * per_point.y,
        art.uv.bottom(),
    ];
    let mut quads = Vec::with_capacity(9);
    for row in 0..3 {
        for col in 0..3 {
            let screen = Rect::from_min_max(pos2(xs[col], ys[row]), pos2(xs[col + 1], ys[row + 1]));
            if screen.width() <= 0.0 || screen.height() <= 0.0 {
                continue;
            }
            let uv = Rect::from_min_max(pos2(us[col], vs[row]), pos2(us[col + 1], vs[row + 1]));
            quads.push((col, row, screen, uv));
        }
    }
    quads
}

/// Copies of a strip of length `step` laid from `from` to `to`, as (start, end, texture
/// start, texture end). Every second copy is mirrored, so neighbours always meet in the
/// same line of the image and no seam shows; the last copy is cut off. A strip too short
/// to repeat is stretched instead.
fn runs(from: f32, to: f32, step: f32, u: (f32, f32)) -> Vec<(f32, f32, f32, f32)> {
    if step < 1.0 || (to - from) / step > 256.0 {
        return vec![(from, to, u.0, u.1)];
    }
    let mut out = Vec::new();
    let mut start = from;
    let mut mirrored = false;
    while start < to - 0.01 {
        let end = (start + step).min(to);
        let shown = (u.1 - u.0) * (end - start) / step;
        out.push(if mirrored {
            (start, end, u.1, u.1 - shown)
        } else {
            (start, end, u.0, u.0 + shown)
        });
        start = end;
        mirrored = !mirrored;
    }
    out
}

/// Like `slice_quads`, but the middle and the edges are repeated at their own size
/// instead of stretched, so a texture such as wood grain keeps its scale on a big card.
pub fn tile_quads(rect: Rect, art: &Sliced) -> Vec<(Rect, Rect)> {
    let [left, top, right, bottom] = art.border;
    let step = vec2(art.size.x - left - right, art.size.y - top - bottom);
    let mut quads = Vec::new();
    for (col, row, screen, uv) in cells(rect, art) {
        let across = (screen.left(), screen.right(), uv.left(), uv.right());
        let down = (screen.top(), screen.bottom(), uv.top(), uv.bottom());
        let xs = if col == 1 {
            runs(across.0, across.1, step.x, (across.2, across.3))
        } else {
            vec![across]
        };
        let ys = if row == 1 {
            runs(down.0, down.1, step.y, (down.2, down.3))
        } else {
            vec![down]
        };
        for y in &ys {
            for x in &xs {
                quads.push((
                    Rect::from_min_max(pos2(x.0, y.0), pos2(x.1, y.1)),
                    Rect::from_min_max(pos2(x.2, y.2), pos2(x.3, y.3)),
                ));
            }
        }
    }
    quads
}

/// The card plate `art` filling `rect`: repeated when `tile` is set, stretched otherwise.
pub fn plate_shape(
    texture: TextureId,
    rect: Rect,
    art: &Sliced,
    tile: bool,
    tint: Color32,
) -> Shape {
    if !tile {
        return sliced_shape(texture, rect, art, tint);
    }
    let mut mesh = Mesh::with_texture(texture);
    for (screen, uv) in tile_quads(rect, art) {
        mesh.add_rect_with_uv(screen, uv, tint);
    }
    Shape::mesh(mesh)
}

/// The nine-slice piece `art` filling `rect`, as one shape.
pub fn sliced_shape(texture: TextureId, rect: Rect, art: &Sliced, tint: Color32) -> Shape {
    let mut mesh = Mesh::with_texture(texture);
    for (screen, uv) in slice_quads(rect, art) {
        mesh.add_rect_with_uv(screen, uv, tint);
    }
    Shape::mesh(mesh)
}

/// Paints the nine-slice piece `art` so that it fills `rect`.
pub fn paint_sliced(
    painter: &Painter,
    texture: TextureId,
    rect: Rect,
    art: &Sliced,
    tint: Color32,
) {
    painter.add(sliced_shape(texture, rect, art, tint));
}

/// Paints `piece` at its own size around `center`.
pub fn paint_piece(painter: &Painter, texture: TextureId, center: Pos2, piece: &Piece) {
    let rect = Rect::from_center_size(center, piece.size);
    painter.image(texture, rect, piece.uv, Color32::WHITE);
}

/// Paints the region `uv` into `rect`, turned by `angle` (radians, clockwise on screen)
/// around the centre of `rect`.
pub fn paint_rotated(painter: &Painter, texture: TextureId, rect: Rect, uv: Rect, angle: f32) {
    let mut mesh = Mesh::with_texture(texture);
    mesh.add_rect_with_uv(rect, uv, Color32::WHITE);
    mesh.rotate(egui::emath::Rot2::from_angle(angle), rect.center());
    painter.add(Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn art() -> Sliced {
        Sliced {
            // The right half of a 200 x 100 pixel image, at scale 2: 50 x 50 points.
            uv: Rect::from_min_max(pos2(0.5, 0.0), pos2(1.0, 1.0)),
            size: vec2(50.0, 50.0),
            border: [10.0, 5.0, 10.0, 5.0],
        }
    }

    #[test]
    fn borders_keep_their_size_and_the_middle_stretches() {
        let rect = Rect::from_min_size(pos2(100.0, 200.0), vec2(300.0, 40.0));
        let quads = slice_quads(rect, &art());
        assert_eq!(quads.len(), 9);
        // Top left corner: 10 x 5 points, the first fifth and tenth of the region.
        let (screen, uv) = quads[0];
        assert_eq!(
            screen,
            Rect::from_min_size(pos2(100.0, 200.0), vec2(10.0, 5.0))
        );
        assert!((uv.left() - 0.5).abs() < 1e-6 && (uv.right() - 0.6).abs() < 1e-6);
        assert!((uv.bottom() - 0.1).abs() < 1e-6);
        // Middle: everything between the borders, from the middle of the region.
        let (screen, uv) = quads[4];
        assert_eq!(
            screen,
            Rect::from_min_max(pos2(110.0, 205.0), pos2(390.0, 235.0))
        );
        assert!((uv.left() - 0.6).abs() < 1e-6 && (uv.right() - 0.9).abs() < 1e-6);
        assert!((uv.top() - 0.1).abs() < 1e-6 && (uv.bottom() - 0.9).abs() < 1e-6);
        // The quads cover the rectangle without gaps.
        let area: f32 = quads.iter().map(|(s, _)| s.area()).sum();
        assert!((area - rect.area()).abs() < 0.01);
    }

    #[test]
    fn borders_shrink_when_the_rectangle_is_smaller_than_they_are() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(10.0, 40.0));
        let quads = slice_quads(rect, &art());
        // No room for a middle column: two columns of 5 points, three rows.
        assert_eq!(quads.len(), 6);
        assert_eq!(quads[0].0.width(), 5.0);
        // The whole border of the image is still shown.
        assert!((quads[0].1.right() - 0.6).abs() < 1e-6);
    }

    #[test]
    fn a_tiled_piece_repeats_its_middle_mirrored_and_cuts_the_last_copy() {
        // Middle of the piece: 30 x 40 points. Room for the middle: 75 x 40.
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(95.0, 50.0));
        let quads = tile_quads(rect, &art());
        // Three copies in the middle column instead of one, in each of three rows.
        assert_eq!(quads.len(), 3 + 3 * 3 + 3);
        let middle: Vec<_> = quads
            .iter()
            .filter(|(s, _)| s.top() == 5.0 && s.left() >= 10.0 && s.right() <= 85.0)
            .collect();
        assert_eq!(middle.len(), 3);
        let (first, second, third) = (middle[0], middle[1], middle[2]);
        assert_eq!((first.0.left(), first.0.right()), (10.0, 40.0));
        assert!((first.1.left() - 0.6).abs() < 1e-6 && (first.1.right() - 0.9).abs() < 1e-6);
        // The second copy runs backwards: it starts where the first one ended.
        assert!((second.1.left() - 0.9).abs() < 1e-6 && (second.1.right() - 0.6).abs() < 1e-6);
        // The third is half a copy, and shows half of the image.
        assert_eq!((third.0.left(), third.0.right()), (70.0, 85.0));
        assert!((third.1.left() - 0.6).abs() < 1e-6 && (third.1.right() - 0.75).abs() < 1e-6);
        // Still no gaps.
        let area: f32 = quads.iter().map(|(s, _)| s.area()).sum();
        assert!((area - rect.area()).abs() < 0.01);
    }

    #[test]
    fn a_tiled_piece_without_a_middle_is_stretched() {
        let mut all_border = art();
        all_border.border = [25.0, 25.0, 25.0, 25.0];
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 200.0));
        assert_eq!(
            tile_quads(rect, &all_border),
            slice_quads(rect, &all_border)
        );
    }

    #[test]
    fn a_piece_without_borders_is_one_quad() {
        let mut plain = art();
        plain.border = [0.0; 4];
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(20.0, 20.0));
        let quads = slice_quads(rect, &plain);
        assert_eq!(quads, vec![(rect, plain.uv)]);
    }
}
