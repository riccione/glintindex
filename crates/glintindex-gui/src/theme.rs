//! Theme application for the egui frontend.
//!
//! Maps [`glintindex_core::Theme`] to semantic color palettes and egui
//! `Visuals` (light/dark), and applies the configured application font
//! size. `Theme::System` follows the OS preference reported by the egui
//! context each frame.
//!
//! Both theme slots are configured up front so switching themes later
//! needs no re-apply.

use eframe::egui::{self, Color32, FontFamily, FontId, Stroke, TextStyle, Widget};

use glintindex_core::Theme;

/// Semantic colors shared by every UI surface in one theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// Central content background.
    pub app_bg: Color32,
    /// Toolbar, side panels, status bar and settings surfaces.
    pub panel_bg: Color32,
    /// Text fields and recessed controls.
    pub input_bg: Color32,
    /// Subtle separators and existing control outlines.
    pub border: Color32,
    /// Headings, labels, values, paths and selected-row text.
    pub text_primary: Color32,
    /// Helper copy, descriptions and dim preview headers.
    pub text_secondary: Color32,
    /// Placeholder text.
    pub text_muted: Color32,
    /// Text in disabled controls.
    pub text_disabled: Color32,
    /// Active states, focus rings, checked controls and enabled badges.
    pub accent: Color32,
    /// Selected rows, navigation selection and match highlights.
    pub accent_soft: Color32,
    /// Error text and destructive hover states.
    pub destructive: Color32,
    /// Destructive hover/focus surface tint.
    pub destructive_soft: Color32,
    /// Slider track.
    pub slider_track: Color32,
}

impl Palette {
    /// Dark-mode semantic tokens.
    pub const DARK: Self = Self {
        app_bg: Color32::from_rgb(0x12, 0x13, 0x15),
        panel_bg: Color32::from_rgb(0x18, 0x1A, 0x1D),
        input_bg: Color32::from_rgb(0x0F, 0x11, 0x13),
        border: Color32::from_rgb(0x2A, 0x2E, 0x33),
        text_primary: Color32::from_rgb(0xE6, 0xE8, 0xEB),
        text_secondary: Color32::from_rgb(0x9A, 0xA1, 0xA9),
        text_muted: Color32::from_rgb(0x76, 0x7E, 0x87),
        text_disabled: Color32::from_rgb(0x5F, 0x66, 0x6E),
        accent: Color32::from_rgb(0x4C, 0x9F, 0xFE),
        accent_soft: Color32::from_rgba_unmultiplied_const(76, 159, 254, 36),
        destructive: Color32::from_rgb(0xE5, 0x6B, 0x6F),
        destructive_soft: Color32::from_rgba_unmultiplied_const(229, 107, 111, 36),
        slider_track: Color32::from_rgb(0x34, 0x3A, 0x42),
    };

    /// Light-mode semantic tokens.
    pub const LIGHT: Self = Self {
        app_bg: Color32::from_rgb(0xF4, 0xF5, 0xF7),
        panel_bg: Color32::from_rgb(0xFF, 0xFF, 0xFF),
        input_bg: Color32::from_rgb(0xF8, 0xF9, 0xFA),
        border: Color32::from_rgb(0xD4, 0xD8, 0xDD),
        text_primary: Color32::from_rgb(0x18, 0x1B, 0x20),
        text_secondary: Color32::from_rgb(0x52, 0x5A, 0x63),
        text_muted: Color32::from_rgb(0x6C, 0x75, 0x7D),
        text_disabled: Color32::from_rgb(0x8A, 0x93, 0x9C),
        accent: Color32::from_rgb(0x1D, 0x6F, 0xD6),
        accent_soft: Color32::from_rgba_unmultiplied_const(29, 111, 214, 26),
        destructive: Color32::from_rgb(0xC9, 0x3B, 0x42),
        destructive_soft: Color32::from_rgba_unmultiplied_const(201, 59, 66, 26),
        slider_track: Color32::from_rgb(0xCB, 0xD2, 0xD9),
    };

    /// Returns the palette for an explicit dark/light flag.
    pub const fn for_dark_mode(dark_mode: bool) -> Self {
        if dark_mode { Self::DARK } else { Self::LIGHT }
    }

    /// Returns the palette used by `ui`.
    pub fn of(ui: &egui::Ui) -> Self {
        Self::for_dark_mode(ui.visuals().dark_mode)
    }
}

/// Recolors a stroke while keeping its width, including zero-width stroked
/// configured as invisible.
fn recolor_stroke(stroke: Stroke, color: Color32) -> Stroke {
    if stroke.width <= 0.0 || stroke.color == Color32::TRANSPARENT {
        stroke
    } else {
        Stroke::new(stroke.width, color)
    }
}

/// Builds egui visuals for one palette, preserving all layout-affecting
/// defaults (spacing, radii, expansion, stroke widths and shadows).
pub fn visuals(palette: &Palette, dark_mode: bool) -> egui::Visuals {
    let mut visuals = if dark_mode {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    visuals.dark_mode = dark_mode;
    visuals.override_text_color = None;
    visuals.weak_text_color = Some(palette.text_secondary);
    visuals.panel_fill = palette.panel_bg;
    visuals.window_fill = palette.panel_bg;
    visuals.window_stroke = recolor_stroke(visuals.window_stroke, palette.border);
    visuals.faint_bg_color = palette.accent_soft;
    visuals.extreme_bg_color = palette.input_bg;
    visuals.text_edit_bg_color = Some(palette.input_bg);
    visuals.hyperlink_color = palette.accent;
    visuals.warn_fg_color = palette.destructive;
    visuals.error_fg_color = palette.destructive;
    visuals.selection.bg_fill = palette.accent_soft;
    visuals.selection.stroke = recolor_stroke(visuals.selection.stroke, palette.accent);
    visuals.text_cursor.stroke = recolor_stroke(visuals.text_cursor.stroke, palette.accent);

    let widgets = &mut visuals.widgets;
    widgets.noninteractive.weak_bg_fill = palette.panel_bg;
    widgets.noninteractive.bg_fill = palette.app_bg;
    widgets.noninteractive.bg_stroke =
        recolor_stroke(widgets.noninteractive.bg_stroke, palette.border);
    widgets.noninteractive.fg_stroke.color = palette.text_primary;

    widgets.inactive.weak_bg_fill = palette.input_bg;
    widgets.inactive.bg_fill = palette.input_bg;
    widgets.inactive.bg_stroke = recolor_stroke(widgets.inactive.bg_stroke, palette.border);
    widgets.inactive.fg_stroke.color = palette.text_primary;

    widgets.hovered.weak_bg_fill = palette.accent_soft;
    widgets.hovered.bg_fill = palette.accent_soft;
    widgets.hovered.bg_stroke = recolor_stroke(widgets.hovered.bg_stroke, palette.border);
    widgets.hovered.fg_stroke.color = palette.text_primary;

    widgets.active.weak_bg_fill = palette.accent_soft;
    widgets.active.bg_fill = palette.accent_soft;
    widgets.active.bg_stroke = recolor_stroke(widgets.active.bg_stroke, palette.accent);
    widgets.active.fg_stroke.color = palette.text_primary;

    widgets.open.weak_bg_fill = palette.input_bg;
    widgets.open.bg_fill = palette.panel_bg;
    widgets.open.bg_stroke = recolor_stroke(widgets.open.bg_stroke, palette.border);
    widgets.open.fg_stroke.color = palette.text_primary;

    visuals
}

/// Applies semantic colors and readable numerics to a slider's scoped
/// egui style.
///
/// egui paints a slider rail from `widgets.inactive.bg_fill`, its active
/// portion from `selection.bg_fill`, and its handle from the active
/// interaction state. The handle keeps a crisp primary-text border in
/// every state. The numeric readout uses body text so it matches the
/// surrounding labels instead of shrinking to egui's button default.
pub fn configure_slider_style(style: &mut egui::Style, palette: Palette) {
    style.drag_value_text_style = TextStyle::Body;

    let visuals = &mut style.visuals;
    visuals.selection.bg_fill = palette.accent;
    visuals.selection.stroke.color = palette.panel_bg;

    let handle_stroke = Stroke::new(1.5, palette.text_primary);
    visuals.widgets.inactive.bg_fill = palette.slider_track;
    visuals.widgets.inactive.fg_stroke = handle_stroke;
    visuals.widgets.hovered.bg_fill = palette.panel_bg;
    visuals.widgets.hovered.fg_stroke = handle_stroke;
    visuals.widgets.active.bg_fill = palette.panel_bg;
    visuals.widgets.active.fg_stroke = handle_stroke;
}

/// Draws `add_contents` with the semantic slider style applied only to
/// that scope.
pub fn slider_scope<R>(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let palette = Palette::of(ui);
    ui.scope(|ui| {
        configure_slider_style(ui.style_mut(), palette);
        add_contents(ui)
    })
    .inner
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

/// Applies the given theme and font size to the egui context.
pub fn apply_theme(ctx: &egui::Context, theme: Theme, font_size: u32) {
    let resolved = resolve_theme(ctx, theme);

    // Configure both slots independently so switching themes later needs
    // no re-apply and never inherits the wrong palette.
    ctx.set_visuals_of(egui::Theme::Dark, visuals(&Palette::DARK, true));
    ctx.set_visuals_of(egui::Theme::Light, visuals(&Palette::LIGHT, false));
    ctx.set_theme(match resolved {
        Theme::Dark => egui::Theme::Dark,
        _ => egui::Theme::Light,
    });

    let size = font_size as f32;
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        ctx.style_mut_of(theme, |style| {
            style
                .text_styles
                .insert(TextStyle::Body, FontId::new(size, FontFamily::Proportional));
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

/// Runs `add_contents` in a disabled UI that uses the semantic disabled
/// text color instead of dimming every color with the global opacity
/// multiplier.
pub fn disabled_scope<R>(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let palette = Palette::of(ui);
    ui.scope(|ui| {
        let visuals = ui.visuals_mut();
        visuals.disabled_alpha = 1.0;
        visuals.weak_text_color = Some(palette.text_disabled);
        for widget_visuals in [
            &mut visuals.widgets.noninteractive,
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            widget_visuals.fg_stroke.color = palette.text_disabled;
        }
        ui.disable();
        add_contents(ui)
    })
    .inner
}

/// Adds a widget, using semantic disabled text colors when `enabled` is
/// false.
pub fn add_enabled<W: Widget>(ui: &mut egui::Ui, enabled: bool, widget: W) -> egui::Response {
    if enabled {
        ui.add(widget)
    } else {
        disabled_scope(ui, |ui| ui.add(widget))
    }
}

/// Adds a `Checkbox` with accent-tinted checked-state colors.
///
/// egui derives both the box fill and label text from widget visuals, so
/// the checked style is scoped to this one widget.
pub fn checkbox(ui: &mut egui::Ui, checked: &mut bool, text: &str) -> egui::Response {
    let palette = Palette::of(ui);
    if *checked && ui.is_enabled() {
        ui.scope(|ui| {
            let visuals = ui.visuals_mut();
            for widget_visuals in [
                &mut visuals.widgets.inactive,
                &mut visuals.widgets.hovered,
                &mut visuals.widgets.active,
            ] {
                widget_visuals.bg_fill = palette.accent_soft;
                widget_visuals.fg_stroke.color = palette.accent;
            }
            ui.checkbox(checked, text)
        })
        .inner
    } else {
        ui.checkbox(checked, text)
    }
}

/// Adds a single-line text input whose placeholder uses the muted token
/// while its normal value keeps the primary text color.
pub fn text_input(ui: &mut egui::Ui, text: &mut String, hint: &str) -> egui::Response {
    text_input_inner(ui, text, hint, None, false)
}

/// Like [`text_input`], with an explicit desired width.
pub fn text_input_with_width(
    ui: &mut egui::Ui,
    text: &mut String,
    hint: &str,
    width: f32,
) -> egui::Response {
    text_input_inner(ui, text, hint, Some(width), false)
}

/// Adds an outlined single-line text input with a crisp border, minimal
/// radius, and semantic hover/focus styling.
pub fn outlined_text_input(ui: &mut egui::Ui, text: &mut String, hint: &str) -> egui::Response {
    text_input_inner(ui, text, hint, None, true)
}

/// Applies the outlined text-input frame style to a scoped style.
pub fn configure_outlined_text_input_style(style: &mut egui::Style, palette: Palette) {
    let radius = egui::CornerRadius::same(2);
    let visuals = &mut style.visuals;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, palette.border);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, palette.accent);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, palette.accent);
    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = radius;
    }
}

fn text_input_inner(
    ui: &mut egui::Ui,
    text: &mut String,
    hint: &str,
    width: Option<f32>,
    outlined: bool,
) -> egui::Response {
    let palette = Palette::of(ui);
    ui.scope(|ui| {
        ui.visuals_mut().weak_text_color = Some(palette.text_muted);
        if outlined {
            configure_outlined_text_input_style(ui.style_mut(), palette);
        }
        let mut edit = egui::TextEdit::singleline(text).hint_text(hint);
        if let Some(width) = width {
            edit = edit.desired_width(width);
        }
        ui.add(edit)
    })
    .inner
}

/// Visual intent for an outlined button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlinedButtonKind {
    Neutral,
    Destructive,
}

/// Applies the semantic outlined-button style to a scoped egui style.
pub fn configure_outlined_button_style(
    style: &mut egui::Style,
    palette: Palette,
    kind: OutlinedButtonKind,
) {
    let (hover_fill, hover_border, hover_text) = match kind {
        OutlinedButtonKind::Neutral => (palette.accent_soft, palette.accent, palette.text_primary),
        OutlinedButtonKind::Destructive => (
            palette.destructive_soft,
            palette.destructive,
            palette.destructive,
        ),
    };
    let radius = egui::CornerRadius::same(2);

    let visuals = &mut style.visuals;
    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = radius;
    }

    visuals.widgets.inactive.weak_bg_fill = palette.panel_bg;
    visuals.widgets.inactive.bg_fill = palette.panel_bg;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, palette.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, palette.text_primary);

    for widget in [&mut visuals.widgets.hovered, &mut visuals.widgets.active] {
        widget.weak_bg_fill = hover_fill;
        widget.bg_fill = hover_fill;
        widget.bg_stroke = Stroke::new(1.0, hover_border);
        widget.fg_stroke = Stroke::new(1.0, hover_text);
    }

    visuals.widgets.open.weak_bg_fill = palette.panel_bg;
    visuals.widgets.open.bg_fill = palette.panel_bg;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, palette.border);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, palette.text_primary);
}

/// Draws an outlined action button with a crisp border and semantic
/// hover/focus styling. `min_width` keeps adjacent action columns aligned.
pub fn outlined_button(
    ui: &mut egui::Ui,
    text: &str,
    kind: OutlinedButtonKind,
    min_width: Option<f32>,
) -> egui::Response {
    let palette = Palette::of(ui);
    ui.scope(|ui| {
        configure_outlined_button_style(ui.style_mut(), palette, kind);
        let mut button = egui::Button::new(text).corner_radius(egui::CornerRadius::same(2));
        if let Some(min_width) = min_width {
            button = button.min_size(egui::vec2(min_width, 0.0));
        }
        let response = ui.add(button);

        let focus_state_id = response.id.with("focus_visible");
        let mut focus_visible = ui
            .data(|data| data.get_temp::<bool>(focus_state_id))
            .unwrap_or(false);
        if response.gained_focus() {
            focus_visible = response
                .focused_via()
                .is_some_and(|direction| direction != egui::FocusDirection::None);
        }
        if response.lost_focus() || !response.has_focus() {
            focus_visible = false;
        }
        ui.data_mut(|data| data.insert_temp(focus_state_id, focus_visible));

        if response.has_focus() && focus_visible {
            let ring_color = match kind {
                OutlinedButtonKind::Neutral => palette.accent,
                OutlinedButtonKind::Destructive => palette.destructive,
            };
            ui.painter().rect_stroke(
                response.rect.expand(2.0),
                egui::CornerRadius::same(2),
                Stroke::new(2.0, ring_color),
                egui::StrokeKind::Middle,
            );
        }

        response
    })
    .inner
}

/// Draws a small button whose foreground becomes the destructive token on
/// hover.
pub fn destructive_hover_small_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let palette = Palette::of(ui);
    ui.scope(|ui| {
        ui.visuals_mut().widgets.hovered.fg_stroke.color = palette.destructive;
        ui.small_button(text)
    })
    .inner
}
