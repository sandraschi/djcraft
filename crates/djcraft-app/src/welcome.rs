#![forbid(unsafe_code)]
//! The welcome screen on the craft "3-3-1" pattern: one line that says what DJCraft is, three
//! starter cards of one click each, three readiness pills that report what was found, and a
//! remembered "show on startup" choice. Drawn over the application in the colours of the
//! active skin; Escape closes it and the Help menu opens it again.

use std::path::PathBuf;

use egui::{pos2, vec2, Align2, Color32, Pos2, RichText, Stroke};

use crate::skins::SkinPalette;
use crate::{DjCraftApp, HelpTab, WorkspaceMode, APP_VERSION};

/// What was picked on the welcome screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WelcomeAction {
    SetUp,
    Play,
    Browse,
    Help,
    Enter,
}

pub(crate) struct WelcomeState {
    pub(crate) open: bool,
    show_on_startup: bool,
}

/// The file that says "do not show on startup", next to the settings file.
fn flag_path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .map(PathBuf::from)?;
    Some(base.join("djcraft").join("welcome_hide.flag"))
}

fn write_choice(path: &std::path::Path, show: bool) -> std::io::Result<()> {
    if show {
        return match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, b"hide")
}

impl WelcomeState {
    /// Closed, with the remembered choice for the checkbox.
    pub(crate) fn load() -> Self {
        Self {
            open: false,
            show_on_startup: !flag_path().is_some_and(|path| path.exists()),
        }
    }

    /// Opens the screen unless that was turned off.
    pub(crate) fn open_on_startup(&mut self) {
        self.open = self.show_on_startup;
    }
}

impl DjCraftApp {
    /// The three things DJCraft needs, as they are now: whether it is there, and in words.
    fn welcome_readiness(&mut self) -> [(bool, String); 3] {
        self.refresh_home_stats();
        let tracks = self.home_track_count();
        [
            if self.audio_out.active {
                (true, format!("Sound: {}", self.audio_out.device_name))
            } else {
                (false, "Sound: no output device".to_string())
            },
            match &self.midi.connected_port {
                Some(port) => (true, format!("Controller: {port}")),
                None => (false, "Controller: none connected".to_string()),
            },
            match tracks {
                Some(0) => (false, "Library: no music yet".to_string()),
                Some(n) => (true, format!("Library: {n} tracks")),
                None => (false, "Library: could not be read".to_string()),
            },
        ]
    }

    /// Draws the welcome screen when it is open and does what was picked on it.
    pub(crate) fn welcome_ui(&mut self, ctx: &egui::Context, palette: &SkinPalette) {
        if !self.welcome.open {
            return;
        }
        let ready = self.welcome_readiness();
        let mut show = self.welcome.show_on_startup;
        let action = draw(ctx, palette, &ready, &mut show);
        if show != self.welcome.show_on_startup {
            self.welcome.show_on_startup = show;
            let saved = flag_path()
                .ok_or_else(|| "no folder for application data".to_string())
                .and_then(|path| write_choice(&path, show).map_err(|e| e.to_string()));
            if let Err(e) = saved {
                self.status_msg = format!("Choice not saved: {e}");
            }
        }
        let Some(action) = action else {
            return;
        };
        self.welcome.open = false;
        let mode = match action {
            WelcomeAction::SetUp => return self.open_setup(),
            WelcomeAction::Help => return self.open_help_tab(HelpTab::GetStarted),
            WelcomeAction::Enter => return,
            WelcomeAction::Play => WorkspaceMode::LiveConsole,
            WelcomeAction::Browse => WorkspaceMode::CratesGigPrep,
        };
        self.workspace_mode = mode;
        self.prev_workspace_mode = mode;
    }
}

fn window_id() -> egui::Id {
    egui::Id::unique("welcome_window")
}

fn draw(
    ctx: &egui::Context,
    palette: &SkinPalette,
    ready: &[(bool, String); 3],
    show_on_startup: &mut bool,
) -> Option<WelcomeAction> {
    let mut action = None;
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        action = Some(WelcomeAction::Enter);
    }
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::unique("welcome_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            // Takes the clicks, so nothing behind it can be hit by accident.
            let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click_and_drag());
            let dim = if palette.is_light { 120 } else { 175 };
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_black_alpha(dim));
        });
    let width = (screen.width() - 96.0).clamp(420.0, 780.0);
    egui::Window::new("Welcome to DJCraft")
        .id(window_id())
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .fixed_size(vec2(width, screen.height() - 80.0))
        .frame(
            egui::Frame::new()
                .corner_radius(10)
                .fill(palette.chassis)
                .stroke(Stroke::new(1.2, palette.card_border))
                .inner_margin(egui::Margin::same(24)),
        )
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                identity(ui, palette);
                ui.add_space(12.0);
                ui.separator();
                ui.add_space(10.0);
                ui.columns(3, |cols| {
                    let cards = [
                        (
                            "1. Set up your gear",
                            "Pick the sound output, connect a controller and add your music: \
                             folders, Plex, or the library of another DJ program.",
                            "Start setup",
                            palette.deck_b,
                            WelcomeAction::SetUp,
                        ),
                        (
                            "2. Play",
                            "Decks, mixer, pads and effects. DJCraft starts with demo tracks on \
                             the decks, so you can try it without any music of your own.",
                            "Open the decks",
                            palette.deck_a,
                            WelcomeAction::Play,
                        ),
                        (
                            "3. Prepare your crates",
                            "Search and sort your music by tempo and key, and build crates for \
                             the next gig.",
                            "Open the crates",
                            palette.deck_c,
                            WelcomeAction::Browse,
                        ),
                    ];
                    for (col, (title, text, button, accent, on_click)) in cols.iter_mut().zip(cards)
                    {
                        if starter_card(col, palette, title, text, button, accent) {
                            action = Some(on_click);
                        }
                    }
                });
                ui.add_space(12.0);
                ui.horizontal_wrapped(|ui| {
                    for (ok, text) in ready {
                        pill(ui, palette, *ok, text);
                    }
                });
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.checkbox(
                        show_on_startup,
                        RichText::new("Show this welcome screen on startup")
                            .color(palette.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(
                                RichText::new("Enter DJCraft")
                                    .size(14.5)
                                    .color(palette.text_primary),
                            )
                            .clicked()
                        {
                            action = Some(WelcomeAction::Enter);
                        }
                        if ui.button("Help").clicked() {
                            action = Some(WelcomeAction::Help);
                        }
                    });
                });
            });
        });
    action
}

fn identity(ui: &mut egui::Ui, palette: &SkinPalette) {
    ui.horizontal(|ui| {
        emblem(ui, palette);
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.label(
                RichText::new(format!("DJCraft  v{APP_VERSION}"))
                    .size(24.0)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.label(
                RichText::new("Mix, scratch and record with up to four decks, on this computer.")
                    .size(14.5)
                    .color(palette.text_primary),
            );
        });
    });
}

/// One starter card; true when its button was clicked.
fn starter_card(
    ui: &mut egui::Ui,
    palette: &SkinPalette,
    title: &str,
    text: &str,
    button: &str,
    accent: Color32,
) -> bool {
    let frame = egui::Frame::new()
        .fill(palette.card_fill)
        .stroke(Stroke::new(1.0, palette.card_border))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(14));
    let shown = frame.show(ui, |ui| {
        ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
            ui.set_min_size(vec2(ui.available_width(), 150.0));
            // The deck colours mark the cards; text keeps the colours that are easy to read.
            let (bar, _) = ui.allocate_exact_size(vec2(34.0, 4.0), egui::Sense::hover());
            ui.painter().rect_filled(bar, 2.0, accent);
            ui.label(
                RichText::new(title)
                    .size(15.5)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.add_space(4.0);
            ui.label(RichText::new(text).size(13.0).color(palette.text_primary));
            ui.add_space(8.0);
            ui.button(button).clicked()
        })
        .inner
    });
    shown.inner
}

/// A readiness pill: green rim and dot when the thing is there, amber when it is not.
fn pill(ui: &mut egui::Ui, palette: &SkinPalette, ok: bool, text: &str) {
    let rim = if ok {
        Color32::from_rgb(34, 197, 94)
    } else {
        Color32::from_rgb(245, 158, 11)
    };
    // Measured before it is placed, so that a row of pills wraps on a small screen; a device
    // name longer than the row is cut.
    let (before, after) = (28.0, 11.0);
    let mut job = egui::text::LayoutJob::simple_singleline(
        text.to_string(),
        egui::FontId::proportional(12.0),
        palette.text_primary,
    );
    job.wrap =
        egui::text::TextWrapping::truncate_at_width(ui.max_rect().width() - before - after - 2.0);
    let galley = ui.painter().layout_job(job);
    let size = vec2(before + galley.size().x + after, 28.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    let p = ui.painter();
    p.rect(
        rect,
        10.0,
        palette.card_fill,
        Stroke::new(1.4, rim),
        egui::StrokeKind::Inside,
    );
    p.circle_filled(rect.left_center() + vec2(16.0, 0.0), 4.2, rim);
    let at = pos2(
        rect.left() + before,
        rect.center().y - galley.size().y / 2.0,
    );
    p.galley(at, galley, palette.text_primary);
    response.on_hover_text(text);
}

/// The emblem: a record with its tone arm, drawn as shapes.
fn emblem(ui: &mut egui::Ui, palette: &SkinPalette) {
    let (rect, _) = ui.allocate_exact_size(vec2(60.0, 60.0), egui::Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 10.0, palette.card_fill);
    p.rect_stroke(
        rect,
        10.0,
        Stroke::new(1.5, palette.card_border),
        egui::StrokeKind::Inside,
    );
    let center: Pos2 = rect.center() + vec2(-4.0, 3.0);
    p.circle_filled(center, 20.0, palette.meter_well());
    for r in [16.5, 13.0] {
        p.circle_stroke(center, r, Stroke::new(1.0, palette.meter_unlit()));
    }
    p.circle_filled(center, 8.0, palette.deck_a);
    p.circle_filled(center, 1.8, palette.meter_well());
    let pivot = pos2(rect.right() - 10.0, rect.top() + 11.0);
    let elbow = pos2(rect.right() - 11.0, rect.center().y + 6.0);
    let needle = center + vec2(12.0, 11.0);
    let arm = Stroke::new(2.4, palette.deck_b);
    p.line_segment([pivot, elbow], arm);
    p.line_segment([elbow, needle], arm);
    p.circle_filled(pivot, 3.6, palette.deck_b);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin_files::contrast;
    use crate::skins::SkinId;

    #[test]
    fn the_choice_is_kept_as_a_file_and_undone_by_removing_it() {
        let dir = std::env::temp_dir().join(format!("djcraft-welcome-{}", std::process::id()));
        let path = dir.join("djcraft").join("welcome_hide.flag");
        write_choice(&path, true).expect("nothing to remove is fine");
        assert!(!path.exists());
        write_choice(&path, false).expect("hide");
        assert!(path.exists());
        write_choice(&path, true).expect("show");
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn its_text_is_readable_on_every_skin() {
        for id in SkinId::ALL {
            let p = id.palette();
            for ground in [p.chassis, p.card_fill] {
                assert!(contrast(p.text_primary, ground) >= 4.5, "{id:?}");
            }
        }
    }

    /// Runs `frames` frames of the screen, the first of them with `events`.
    fn run(events: Vec<egui::Event>) -> Option<WelcomeAction> {
        let ctx = egui::Context::default();
        let ready = [
            (true, "a".to_string()),
            (false, "b".to_string()),
            (true, "c".to_string()),
        ];
        let mut picked = None;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                pos2(0.0, 0.0),
                vec2(1400.0, 900.0),
            )),
            events,
            ..egui::RawInput::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            let mut show = true;
            let ctx = ui.ctx().clone();
            picked = picked.or(draw(&ctx, &SkinId::default().palette(), &ready, &mut show));
        });
        output.textures_delta.clear();
        picked
    }

    /// Clicks the middle of the text `label`; gives what was picked and the checkbox.
    fn click(label: &str) -> (Option<WelcomeAction>, bool) {
        fn find(shape: &egui::Shape, label: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.visual_bounding_rect().center())
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, label)),
                _ => None,
            }
        }
        let ctx = egui::Context::default();
        let ready = [
            (true, "a".to_string()),
            (false, "b".to_string()),
            (true, "c".to_string()),
        ];
        let (mut picked, mut show, mut target) = (None, true, None);
        // Two frames to settle, then move, press and release.
        for step in 0..5 {
            let events = match (step, target) {
                (2, Some(at)) => vec![egui::Event::PointerMoved(at)],
                (3 | 4, Some(pos)) => vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: step == 3,
                    modifiers: egui::Modifiers::NONE,
                }],
                _ => Vec::new(),
            };
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    pos2(0.0, 0.0),
                    vec2(1400.0, 900.0),
                )),
                time: Some(f64::from(step) * 0.05),
                events,
                ..egui::RawInput::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let ctx = ui.ctx().clone();
                let now = draw(&ctx, &SkinId::default().palette(), &ready, &mut show);
                picked = picked.or(now);
            });
            target = output.shapes.iter().find_map(|s| find(&s.shape, label));
            assert!(
                target.is_some() || step == 0,
                "{label} is not on the screen"
            );
            output.textures_delta.clear();
        }
        (picked, show)
    }

    #[test]
    fn every_button_does_what_it_says() {
        for (label, action) in [
            ("Start setup", WelcomeAction::SetUp),
            ("Open the decks", WelcomeAction::Play),
            ("Open the crates", WelcomeAction::Browse),
            ("Help", WelcomeAction::Help),
            ("Enter DJCraft", WelcomeAction::Enter),
        ] {
            assert_eq!(click(label), (Some(action), true), "{label}");
        }
        assert_eq!(click("Show this welcome screen on startup"), (None, false));
        assert_eq!(click("2. Play"), (None, true));
    }

    #[test]
    fn it_stays_inside_a_small_screen_even_with_a_long_device_name() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(640.0, 360.0));
        let ready = [
            (true, format!("Sound: {}", "Loudspeaker ".repeat(20))),
            (false, "Controller: none connected".to_string()),
            (false, "Library: no music yet".to_string()),
        ];
        for _ in 0..4 {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..egui::RawInput::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let ctx = ui.ctx().clone();
                let _ = draw(&ctx, &SkinId::default().palette(), &ready, &mut true);
            });
            output.textures_delta.clear();
        }
        let window = ctx
            .memory(|m| m.area_rect(window_id()))
            .expect("the window is there");
        assert!(screen.contains_rect(window), "{window:?}");
    }

    #[test]
    fn escape_closes_it_and_nothing_else_does_on_its_own() {
        assert_eq!(run(Vec::new()), None);
        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        assert_eq!(run(vec![escape]), Some(WelcomeAction::Enter));
    }
}
