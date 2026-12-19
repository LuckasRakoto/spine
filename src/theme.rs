//! Look & feel: a flat, rounded, low-contrast style in light and dark
//! variants sharing one accent colour.

use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Theme, Visuals, vec2};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeChoice {
    Light,
    Dark,
    /// Follow the operating system's light/dark setting.
    #[default]
    System,
}

impl ThemeChoice {
    pub const ALL: [ThemeChoice; 3] = [ThemeChoice::Light, ThemeChoice::Dark, ThemeChoice::System];

    pub fn label(self) -> &'static str {
        match self {
            ThemeChoice::Light => "Light",
            ThemeChoice::Dark => "Dark",
            ThemeChoice::System => "System",
        }
    }

    fn preference(self) -> egui::ThemePreference {
        match self {
            ThemeChoice::Light => egui::ThemePreference::Light,
            ThemeChoice::Dark => egui::ThemePreference::Dark,
            ThemeChoice::System => egui::ThemePreference::System,
        }
    }

    /// The opposite of the theme currently shown (for the quick toggle).
    pub fn toggled(current: Theme) -> Self {
        match current {
            Theme::Dark => ThemeChoice::Light,
            Theme::Light => ThemeChoice::Dark,
        }
    }
}

/// Colours that are not part of egui's `Visuals`.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub accent: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub sidebar: Color32,
    pub panel: Color32,
    pub surface: Color32,
    pub sunken: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub error: Color32,
}

pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            accent: Color32::from_rgb(122, 146, 255),
            accent_soft: Color32::from_rgba_unmultiplied(122, 146, 255, 46),
            on_accent: Color32::from_rgb(16, 18, 28),
            sidebar: Color32::from_rgb(22, 23, 26),
            panel: Color32::from_rgb(30, 31, 35),
            surface: Color32::from_rgb(38, 40, 45),
            sunken: Color32::from_rgb(25, 26, 29),
            border: Color32::from_rgb(48, 50, 56),
            text: Color32::from_rgb(222, 224, 230),
            muted: Color32::from_rgb(140, 145, 155),
            success: Color32::from_rgb(98, 200, 130),
            warning: Color32::from_rgb(235, 180, 80),
            error: Color32::from_rgb(240, 110, 110),
        }
    } else {
        Palette {
            accent: Color32::from_rgb(70, 98, 230),
            accent_soft: Color32::from_rgba_unmultiplied(70, 98, 230, 34),
            on_accent: Color32::WHITE,
            sidebar: Color32::from_rgb(236, 237, 241),
            panel: Color32::from_rgb(248, 248, 250),
            surface: Color32::WHITE,
            sunken: Color32::from_rgb(242, 243, 246),
            border: Color32::from_rgb(222, 224, 230),
            text: Color32::from_rgb(30, 33, 40),
            muted: Color32::from_rgb(110, 116, 128),
            success: Color32::from_rgb(30, 140, 70),
            warning: Color32::from_rgb(190, 120, 0),
            error: Color32::from_rgb(200, 50, 50),
        }
    }
}

/// Palette of the theme a `Ui` is currently drawn with.
pub fn current(ui: &egui::Ui) -> Palette {
    palette(ui.visuals().dark_mode)
}

pub fn visuals(dark: bool) -> Visuals {
    let p = palette(dark);
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    let radius = CornerRadius::same(6);

    v.panel_fill = p.panel;
    v.window_fill = p.surface;
    v.extreme_bg_color = p.sunken;
    v.text_edit_bg_color = Some(p.sunken);
    v.faint_bg_color = if dark { Color32::from_rgb(34, 35, 40) } else { Color32::from_rgb(244, 245, 248) };
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.error;
    v.selection.bg_fill = if dark { Color32::from_rgb(52, 64, 112) } else { Color32::from_rgb(205, 214, 252) };
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.override_text_color = None;
    v.collapsing_header_frame = false;
    v.window_shadow.color = Color32::from_black_alpha(if dark { 90 } else { 28 });
    v.popup_shadow.color = Color32::from_black_alpha(if dark { 80 } else { 24 });

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.panel;
    w.noninteractive.weak_bg_fill = p.panel;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border); // separators
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.noninteractive.corner_radius = radius;

    let (inactive, hovered, active) = if dark {
        (Color32::from_rgb(44, 46, 52), Color32::from_rgb(54, 57, 64), Color32::from_rgb(64, 68, 77))
    } else {
        (Color32::from_rgb(234, 235, 240), Color32::from_rgb(224, 226, 233), Color32::from_rgb(212, 215, 224))
    };
    for (wv, fill) in [(&mut w.inactive, inactive), (&mut w.hovered, hovered), (&mut w.active, active), (&mut w.open, hovered)] {
        wv.bg_fill = fill;
        wv.weak_bg_fill = fill;
        wv.corner_radius = radius;
        wv.bg_stroke = Stroke::NONE;
        wv.fg_stroke = Stroke::new(1.0, p.text);
        wv.expansion = 0.0;
    }
    w.hovered.bg_stroke = Stroke::new(1.0, p.border);
    w.active.bg_stroke = Stroke::new(1.0, p.accent);
    v
}

fn style(dark: bool, base: &egui::Style) -> egui::Style {
    let mut s = base.clone();
    s.visuals = visuals(dark);
    s.spacing.item_spacing = vec2(8.0, 6.0);
    s.spacing.button_padding = vec2(10.0, 4.0);
    s.spacing.interact_size.y = 24.0;
    s.spacing.window_margin = egui::Margin::same(14);
    s.spacing.menu_margin = egui::Margin::same(8);
    s.text_styles = [
        (TextStyle::Small, FontId::new(11.5, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(14.0, FontFamily::Proportional)),
        (TextStyle::Heading, FontId::new(21.0, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace)),
    ]
    .into();
    s
}

/// Nunito (SIL OFL 1.1, see `assets/fonts/OFL-Nunito.txt`): a rounded,
/// friendly sans used for all UI text. It is a variable font, shown at a
/// medium weight so small labels stay sturdy. egui's own fonts remain as
/// fallbacks for symbols Nunito lacks.
const UI_FONT: &[u8] = include_bytes!("../assets/fonts/Nunito.ttf");
const UI_FONT_WEIGHT: f32 = 500.0;

/// Make Nunito the first choice for proportional text.
pub fn install_fonts(ctx: &egui::Context) {
    use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily, VariationCoords};
    let mut data = egui::FontData::from_static(UI_FONT);
    data.tweak.coords = VariationCoords::new([(b"wght", UI_FONT_WEIGHT)]);
    ctx.add_font(FontInsert::new(
        "Nunito",
        data,
        vec![InsertFontFamily { family: FontFamily::Proportional, priority: FontPriority::Highest }],
    ));
}

/// How long panels take to slide in or out, and egui's other animations
/// (menus, fades) with animations on: short, so it still feels snappy.
pub const ANIMATION_SECS: f32 = 0.12;

/// Show `panel` when `open`, sliding in and out over the animation time
/// (at once with animations off).
///
/// The panel still opens and closes only from the app (its button or
/// shortcut), as without the animation: egui's drag-past-the-edge and
/// double-click to close change a copy of `open` that's dropped, and a
/// closed panel leaves no grab handle.
pub fn slide<R>(panel: egui::Panel, ui: &mut egui::Ui, open: bool, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> Option<egui::InnerResponse<R>> {
    let mut open = open;
    panel.drag_to_open(false).show_collapsible(ui, &mut open, add_contents)
}

/// Install both theme styles and select the preferred one. With
/// `animations` off, nothing animates: panels appear and go at once.
pub fn apply(ctx: &egui::Context, choice: ThemeChoice, zoom: f32, animations: bool) {
    let time = if animations { ANIMATION_SECS } else { 0.0 };
    let base = ctx.style_of(Theme::Dark);
    ctx.set_style_of(Theme::Dark, egui::Style { animation_time: time, ..style(true, &base) });
    let base = ctx.style_of(Theme::Light);
    ctx.set_style_of(Theme::Light, egui::Style { animation_time: time, ..style(false, &base) });
    ctx.set_theme(choice.preference());
    ctx.set_zoom_factor(zoom.clamp(0.6, 2.5));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_choice_serializes_and_defaults_to_system() {
        assert_eq!(ThemeChoice::default(), ThemeChoice::System);
        let json = serde_json::to_string(&ThemeChoice::Light).unwrap();
        assert_eq!(serde_json::from_str::<ThemeChoice>(&json).unwrap(), ThemeChoice::Light);
    }

    #[test]
    fn toggle_goes_to_the_opposite_theme() {
        assert_eq!(ThemeChoice::toggled(Theme::Dark), ThemeChoice::Light);
        assert_eq!(ThemeChoice::toggled(Theme::Light), ThemeChoice::Dark);
    }

    #[test]
    fn visuals_match_mode_and_use_accent() {
        for dark in [true, false] {
            let v = visuals(dark);
            assert_eq!(v.dark_mode, dark);
            assert_eq!(v.hyperlink_color, palette(dark).accent);
            assert_eq!(v.panel_fill, palette(dark).panel);
        }
    }

    /// Text must stay readable on panels in both themes (WCAG AA ≥ 4.5:1).
    #[test]
    fn text_contrast_is_readable() {
        fn luminance(c: Color32) -> f32 {
            let ch = |v: u8| {
                let v = v as f32 / 255.0;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
        }
        fn contrast(a: Color32, b: Color32) -> f32 {
            let (la, lb) = (luminance(a), luminance(b));
            (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
        }
        for dark in [true, false] {
            let p = palette(dark);
            for bg in [p.panel, p.sidebar, p.surface, p.sunken] {
                assert!(contrast(p.text, bg) >= 4.5, "text on {bg:?} (dark={dark})");
                assert!(contrast(p.muted, bg) >= 3.0, "muted text on {bg:?} (dark={dark})");
            }
            assert!(contrast(p.on_accent, p.accent) >= 4.5, "button text on accent (dark={dark})");
        }
    }

    #[test]
    fn apply_installs_both_styles() {
        let ctx = egui::Context::default();
        apply(&ctx, ThemeChoice::Light, 1.0, true);
        assert!(!ctx.style_of(Theme::Light).visuals.dark_mode);
        assert!(ctx.style_of(Theme::Dark).visuals.dark_mode);
        assert_eq!(ctx.style_of(Theme::Light).visuals.panel_fill, palette(false).panel);
        assert_eq!(ctx.style_of(Theme::Dark).animation_time, ANIMATION_SECS);
        apply(&ctx, ThemeChoice::Light, 1.0, false);
        assert_eq!(ctx.style_of(Theme::Light).animation_time, 0.0, "nothing animates");
    }
}
