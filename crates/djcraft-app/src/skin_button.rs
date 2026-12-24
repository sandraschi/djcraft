#![forbid(unsafe_code)]
//! The button of the console: an egui button that a skin with images can paint. Without
//! button art it is the plain egui button it stands in for, with the same size and look.

use egui::{Color32, Response, Shape, Ui, Vec2, Widget, WidgetText};

use crate::skin_draw::{sliced_shape, ButtonArt, SkinArt, Sliced};

/// A console button. Layout, text, clicks and keyboard are egui's; only the background
/// comes from the skin.
pub struct SkinButton<'a> {
    art: &'a SkinArt,
    text: WidgetText,
    small: bool,
    fill: Option<Color32>,
    lit: bool,
    min_size: Vec2,
}

impl<'a> SkinButton<'a> {
    pub fn new(art: &'a SkinArt, text: impl Into<WidgetText>) -> Self {
        Self {
            art,
            text: text.into(),
            small: false,
            fill: None,
            lit: false,
            min_size: Vec2::ZERO,
        }
    }

    /// A low button, like `Ui::small_button`.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// The colour of the button. Without art it fills the button; with art it colours the
    /// lit image when the button is [`lit`](Self::lit).
    pub fn fill(mut self, fill: Color32) -> Self {
        self.fill = Some(fill);
        self
    }

    /// Whether the button shows as switched on.
    pub fn lit(mut self, lit: bool) -> Self {
        self.lit = lit;
        self
    }

    pub fn min_size(mut self, min_size: Vec2) -> Self {
        self.min_size = min_size;
        self
    }
}

/// The image and tint of a button in the given state. A lit button is its `on` image
/// multiplied by its colour; an unlit one is drawn as the skin painted it.
pub fn button_look(
    art: &ButtonArt,
    lit: Option<Color32>,
    hovered: bool,
    pressed: bool,
    enabled: bool,
) -> (Sliced, Color32) {
    let (image, tint) = match lit {
        Some(colour) if pressed => (art.on, shade(colour, 0.8)),
        Some(colour) => (art.on, colour),
        None if pressed => (art.pressed.unwrap_or(art.off), Color32::WHITE),
        None if hovered => (art.hover.unwrap_or(art.off), Color32::WHITE),
        None => (art.off, Color32::WHITE),
    };
    let tint = if enabled {
        tint
    } else {
        tint.gamma_multiply(0.45)
    };
    (image, tint)
}

/// `colour` with its brightness multiplied by `factor`.
fn shade(colour: Color32, factor: f32) -> Color32 {
    let part = |v: u8| (f32::from(v) * factor).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_premultiplied(
        part(colour.r()),
        part(colour.g()),
        part(colour.b()),
        colour.a(),
    )
}

impl Widget for SkinButton<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let mut button = egui::Button::new(self.text).min_size(self.min_size);
        if self.small {
            button = button.small();
        }
        let Some(art) = self.art.button else {
            if let Some(fill) = self.fill {
                button = button.fill(fill);
            }
            return ui.add(button);
        };
        // The image goes under the text, so its place is taken before the button paints.
        let slot = ui.painter().add(Shape::Noop);
        // egui lays the button out as always but paints no background of its own: its fill
        // and border turn clear while keeping their widths, so the size does not change.
        let widgets = ui.visuals().widgets.clone();
        let own = &mut ui.visuals_mut().widgets;
        for state in [
            &mut own.noninteractive,
            &mut own.inactive,
            &mut own.hovered,
            &mut own.active,
            &mut own.open,
        ] {
            state.bg_fill = Color32::TRANSPARENT;
            state.weak_bg_fill = Color32::TRANSPARENT;
            state.bg_stroke.color = Color32::TRANSPARENT;
        }
        let response = ui.add(button);
        ui.visuals_mut().widgets = widgets;
        if ui.is_rect_visible(response.rect) {
            let lit = self
                .lit
                .then(|| self.fill.unwrap_or(ui.visuals().selection.bg_fill));
            let (image, tint) = button_look(
                &art,
                lit,
                response.hovered(),
                response.is_pointer_button_down_on(),
                ui.is_enabled(),
            );
            // A small button has no room above and below its text; the key is drawn a
            // little larger than the button so its rim does not run into the letters.
            let rect = if self.small {
                response.rect.expand2(egui::vec2(1.0, 2.0))
            } else {
                response.rect
            };
            ui.painter()
                .set(slot, sliced_shape(self.art.texture, rect, &image, tint));
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2, Rect};

    fn image(n: f32) -> Sliced {
        Sliced {
            uv: Rect::from_min_size(pos2(n / 10.0, 0.0), vec2(0.1, 0.1)),
            size: vec2(20.0, 12.0),
            border: [4.0; 4],
        }
    }

    fn art(with_states: bool) -> ButtonArt {
        ButtonArt {
            off: image(0.0),
            on: image(1.0),
            hover: with_states.then(|| image(2.0)),
            pressed: with_states.then(|| image(3.0)),
        }
    }

    #[test]
    fn an_unlit_button_is_drawn_as_painted_in_each_state() {
        let art = art(true);
        assert_eq!(
            button_look(&art, None, false, false, true),
            (art.off, Color32::WHITE)
        );
        assert_eq!(button_look(&art, None, true, false, true).0, image(2.0));
        // Pressed wins over hovered: the pointer is over a button it holds down.
        assert_eq!(button_look(&art, None, true, true, true).0, image(3.0));
    }

    #[test]
    fn missing_states_fall_back_to_the_unlit_image() {
        let art = art(false);
        assert_eq!(button_look(&art, None, true, false, true).0, art.off);
        assert_eq!(button_look(&art, None, true, true, true).0, art.off);
    }

    #[test]
    fn a_lit_button_takes_its_colour_and_darkens_when_pressed() {
        let art = art(true);
        let amber = Color32::from_rgb(245, 158, 11);
        assert_eq!(
            button_look(&art, Some(amber), true, false, true),
            (art.on, amber)
        );
        let (pressed, tint) = button_look(&art, Some(amber), true, true, true);
        assert_eq!(pressed, art.on);
        assert_eq!(tint, Color32::from_rgb(196, 126, 9));
    }

    #[test]
    fn a_disabled_button_is_faded() {
        let (_, tint) = button_look(&art(true), None, false, false, false);
        assert!(tint.a() < 140 && tint.r() < 140, "{tint:?}");
    }
}
