//! Theme tokens and egui visual-style application.
//!
//! Both Light and Dark modes derive every surface, control, and semantic
//! color from the same typed palette. This keeps contrast and hierarchy
//! consistent instead of inheriting stock egui grays.

use eframe::egui::{self, Color32, FontFamily, FontId, Stroke, TextStyle};

use glintindex_core::Theme;

/// Resolved visual mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Light,
    Dark,
}

/// Semantic color palette shared by every screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub app_bg: Color32,
    pub surface: Color32,
    pub surface_recessed: Color32,
    pub input_well: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub text_disabled: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub on_accent: Color32,
    pub selection_bg: Color32,
    pub selection_bar: Color32,
    pub control_bg: Color32,
    pub control_hover: Color32,
    pub control_active: Color32,
    pub disabled_bg: Color32,
    pub disabled_border: Color32,
    pub destructive: Color32,
    pub destructive_hover_bg: Color32,
    pub destructive_border: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub error: Color32,
    pub focus_ring: Color32,
    pub match_bg: Color32,
    pub match_fg: Color32,
}

impl Palette {
    pub const fn dark() -> Self {
        Self {
            app_bg: Color32::from_rgb(0x12, 0x13, 0x15),
            surface: Color32::from_rgb(0x18, 0x1A, 0x1D),
            surface_recessed: Color32::from_rgb(0x14, 0x16, 0x19),
            input_well: Color32::from_rgb(0x0F, 0x11, 0x13),
            border: Color32::from_rgb(0x2B, 0x30, 0x37),
            border_strong: Color32::from_rgb(0x3D, 0x45, 0x4F),
            text_primary: Color32::from_rgb(0xE6, 0xE8, 0xEB),
            text_secondary: Color32::from_rgb(0x9A, 0xA1, 0xA9),
            // Slightly lifted from #6E7680 to keep normal muted text AA-readable.
            text_muted: Color32::from_rgb(0x7E, 0x87, 0x92),
            text_disabled: Color32::from_rgb(0x7A, 0x83, 0x8D),
            accent: Color32::from_rgb(0x4C, 0x9F, 0xFE),
            accent_hover: Color32::from_rgb(0x70, 0xB4, 0xFF),
            on_accent: Color32::from_rgb(0x0B, 0x12, 0x20),
            selection_bg: Color32::from_rgb(0x1D, 0x35, 0x54),
            selection_bar: Color32::from_rgb(0x4C, 0x9F, 0xFE),
            control_bg: Color32::from_rgb(0x20, 0x23, 0x28),
            control_hover: Color32::from_rgb(0x29, 0x2D, 0x34),
            control_active: Color32::from_rgb(0x32, 0x38, 0x41),
            disabled_bg: Color32::from_rgb(0x1A, 0x1C, 0x20),
            disabled_border: Color32::from_rgb(0x29, 0x2D, 0x33),
            destructive: Color32::from_rgb(0xF0, 0x8A, 0x8A),
            destructive_hover_bg: Color32::from_rgb(0x3B, 0x20, 0x23),
            destructive_border: Color32::from_rgb(0x6B, 0x35, 0x3A),
            success: Color32::from_rgb(0x5E, 0xC9, 0x8A),
            warning: Color32::from_rgb(0xE8, 0xB5, 0x63),
            error: Color32::from_rgb(0xFF, 0x8A, 0x8A),
            focus_ring: Color32::from_rgb(0x4C, 0x9F, 0xFE),
            match_bg: Color32::from_rgb(0xE6, 0xC3, 0x4A),
            match_fg: Color32::from_rgb(0x18, 0x1A, 0x1D),
        }
    }

    pub const fn light() -> Self {
        Self {
            app_bg: Color32::from_rgb(0xF4, 0xF5, 0xF7),
            surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            surface_recessed: Color32::from_rgb(0xF1, 0xF3, 0xF6),
            input_well: Color32::from_rgb(0xF8, 0xF9, 0xFA),
            border: Color32::from_rgb(0xD9, 0xDE, 0xE4),
            border_strong: Color32::from_rgb(0xB8, 0xC1, 0xCB),
            text_primary: Color32::from_rgb(0x18, 0x1B, 0x20),
            text_secondary: Color32::from_rgb(0x5A, 0x62, 0x6A),
            // Slightly deeper than #6C757D so muted labels pass AA on app/input wells.
            text_muted: Color32::from_rgb(0x66, 0x6F, 0x78),
            text_disabled: Color32::from_rgb(0x80, 0x89, 0x93),
            accent: Color32::from_rgb(0x1D, 0x6F, 0xD6),
            accent_hover: Color32::from_rgb(0x16, 0x5D, 0xB8),
            on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            selection_bg: Color32::from_rgb(0xDD, 0xEA, 0xFB),
            selection_bar: Color32::from_rgb(0x1D, 0x6F, 0xD6),
            control_bg: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            control_hover: Color32::from_rgb(0xEE, 0xF2, 0xF6),
            control_active: Color32::from_rgb(0xE2, 0xE8, 0xEF),
            disabled_bg: Color32::from_rgb(0xEC, 0xEF, 0xF2),
            disabled_border: Color32::from_rgb(0xD5, 0xDB, 0xE1),
            destructive: Color32::from_rgb(0xB4, 0x29, 0x1E),
            destructive_hover_bg: Color32::from_rgb(0xFD, 0xEC, 0xEA),
            destructive_border: Color32::from_rgb(0xE3, 0xA5, 0x9E),
            success: Color32::from_rgb(0x1B, 0x7F, 0x4B),
            warning: Color32::from_rgb(0x8A, 0x5A, 0x00),
            error: Color32::from_rgb(0xB4, 0x29, 0x1E),
            focus_ring: Color32::from_rgb(0x1D, 0x6F, 0xD6),
            match_bg: Color32::from_rgb(0xFF, 0xE5, 0x8A),
            match_fg: Color32::from_rgb(0x18, 0x1B, 0x20),
        }
    }

    pub fn for_mode(mode: Mode) -> Self {
        match mode {
            Mode::Light => Self::light(),
            Mode::Dark => Self::dark(),
        }
    }

    pub fn for_visuals(visuals: &egui::Visuals) -> Self {
        if visuals.dark_mode {
            Self::dark()
        } else {
            Self::light()
        }
    }

    pub fn for_ui(ui: &egui::Ui) -> Self {
        Self::for_visuals(ui.visuals())
    }
}

/// Shared geometry constants.
pub mod metrics {
    pub const SPACE_2: f32 = 8.0;
    pub const SPACE_3: f32 = 12.0;
    pub const SPACE_4: f32 = 16.0;
    pub const RADIUS_SM: u8 = 6;
    pub const RADIUS_MD: u8 = 8;
    pub const RADIUS_LG: u8 = 12;
    pub const CONTROL_HEIGHT: f32 = 34.0;
    pub const TOOLBAR_HEIGHT: f32 = 56.0;
}

/// Resolves `Theme::System` against the OS preference of the context.
pub fn resolve_theme(ctx: &egui::Context, theme: Theme) -> Theme {
    match theme {
        Theme::System => {
            if ctx.system_theme() == Some(egui::Theme::Dark) {
                Theme::Dark
            } else {
                Theme::Light
            }
        }
        other => other,
    }
}

/// Resolves a configured theme for tests and callers that do not need OS lookup.
#[cfg(test)]
pub fn mode_for_theme(theme: Theme) -> Mode {
    match theme {
        Theme::Dark => Mode::Dark,
        Theme::Light | Theme::System => Mode::Light,
    }
}

fn configured_visuals(mode: Mode) -> egui::Visuals {
    let p = Palette::for_mode(mode);
    let mut visuals = match mode {
        Mode::Dark => egui::Visuals::dark(),
        Mode::Light => egui::Visuals::light(),
    };

    visuals.panel_fill = p.app_bg;
    visuals.window_fill = p.surface;
    visuals.window_stroke = Stroke::new(1.0, p.border);
    visuals.extreme_bg_color = p.input_well;
    visuals.faint_bg_color = p.surface_recessed;
    visuals.hyperlink_color = p.accent;
    visuals.warn_fg_color = p.warning;
    visuals.error_fg_color = p.error;
    visuals.selection.bg_fill = p.selection_bg;
    visuals.selection.stroke = Stroke::new(1.5, p.focus_ring);
    visuals.text_cursor.stroke = Stroke::new(2.0, p.accent);

    let w = &mut visuals.widgets;
    w.noninteractive.bg_fill = p.surface;
    w.noninteractive.weak_bg_fill = p.surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text_primary);
    w.noninteractive.corner_radius = egui::CornerRadius::same(metrics::RADIUS_MD);

    w.inactive.bg_fill = p.control_bg;
    w.inactive.weak_bg_fill = p.control_bg;
    w.inactive.bg_stroke = Stroke::new(1.0, p.border);
    w.inactive.fg_stroke = Stroke::new(1.0, p.text_primary);
    w.inactive.corner_radius = egui::CornerRadius::same(metrics::RADIUS_SM);

    w.hovered.bg_fill = p.control_hover;
    w.hovered.weak_bg_fill = p.control_hover;
    w.hovered.bg_stroke = Stroke::new(1.0, p.border_strong);
    w.hovered.fg_stroke = Stroke::new(1.0, p.text_primary);
    w.hovered.corner_radius = egui::CornerRadius::same(metrics::RADIUS_SM);

    w.active.bg_fill = p.control_active;
    w.active.weak_bg_fill = p.control_active;
    w.active.bg_stroke = Stroke::new(1.0, p.accent);
    w.active.fg_stroke = Stroke::new(1.0, p.text_primary);
    w.active.corner_radius = egui::CornerRadius::same(metrics::RADIUS_SM);

    w.open.bg_fill = p.control_hover;
    w.open.weak_bg_fill = p.control_hover;
    w.open.bg_stroke = Stroke::new(1.0, p.accent);
    w.open.fg_stroke = Stroke::new(1.0, p.text_primary);

    visuals
}

/// Applies the given theme and font size to the egui context.
pub fn apply_theme(ctx: &egui::Context, theme: Theme, font_size: u32) {
    let resolved = resolve_theme(ctx, theme);
    ctx.set_theme(match resolved {
        Theme::Dark => egui::Theme::Dark,
        _ => egui::Theme::Light,
    });

    // Configure both slots so switching themes later needs no re-apply.
    ctx.set_visuals_of(egui::Theme::Dark, configured_visuals(Mode::Dark));
    ctx.set_visuals_of(egui::Theme::Light, configured_visuals(Mode::Light));

    let size = font_size as f32;
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        ctx.style_mut_of(theme, |style| {
            style.spacing.item_spacing = egui::vec2(8.0, 8.0);
            style.spacing.button_padding = egui::vec2(10.0, 6.0);
            style.spacing.interact_size.y = metrics::CONTROL_HEIGHT;
            style.spacing.combo_height = 240.0;
            style.spacing.scroll.bar_width = 8.0;
            style.visuals = configured_visuals(match theme {
                egui::Theme::Dark => Mode::Dark,
                egui::Theme::Light => Mode::Light,
            });

            style
                .text_styles
                .insert(TextStyle::Body, FontId::new(size, FontFamily::Proportional));
            style.text_styles.insert(
                TextStyle::Button,
                FontId::new(size, FontFamily::Proportional),
            );
            style.text_styles.insert(
                TextStyle::Small,
                FontId::new(size * 0.875, FontFamily::Proportional),
            );
            style.text_styles.insert(
                TextStyle::Heading,
                FontId::new(size * 1.35, FontFamily::Proportional),
            );
            style.text_styles.insert(
                TextStyle::Monospace,
                FontId::new(size, FontFamily::Monospace),
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color32) -> f64 {
        let channel = |v: u8| {
            let s = v as f64 / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f64 {
        let (la, lb) = (luminance(a), luminance(b));
        let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn semantic_text_tokens_pass_contrast_in_both_modes() {
        for palette in [Palette::dark(), Palette::light()] {
            for surface in [
                palette.app_bg,
                palette.surface,
                palette.input_well,
                palette.surface_recessed,
            ] {
                for text in [
                    palette.text_primary,
                    palette.text_secondary,
                    palette.text_muted,
                ] {
                    let ratio = contrast(text, surface);
                    assert!(
                        ratio >= 4.5,
                        "contrast {ratio:.2} below AA for {text:?} on {surface:?}"
                    );
                }
            }
            assert!(contrast(palette.on_accent, palette.accent) >= 4.5);
            assert!(contrast(palette.match_fg, palette.match_bg) >= 7.0);
        }
    }

    #[test]
    fn surface_tiers_are_distinct() {
        for p in [Palette::dark(), Palette::light()] {
            assert_ne!(p.app_bg, p.surface);
            assert_ne!(p.surface, p.input_well);
            assert_ne!(p.app_bg, p.input_well);
        }
    }

    #[test]
    fn mode_resolution_maps_explicit_themes() {
        assert_eq!(mode_for_theme(Theme::Dark), Mode::Dark);
        assert_eq!(mode_for_theme(Theme::Light), Mode::Light);
    }
}
