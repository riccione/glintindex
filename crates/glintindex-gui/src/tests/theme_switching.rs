//! Theme switching tests.
//!
//! Verifies egui `Visuals`/font mapping for Light/Dark/System and the
//! settings page enumeration.

use eframe::egui::{self, Color32, FontFamily, TextStyle};
use glintindex_core::Theme;

use crate::app::{GlintApp, SettingsPage, View};
use crate::theme::{
    OutlinedButtonKind, Palette, apply_theme, configure_outlined_button_style,
    configure_outlined_text_input_style, configure_slider_style, visuals,
};
use crate::ui::settings::{step_theme, use_theme_dropdown};

use super::{run_ui, setup_test_app, test_context};

#[test]
fn test_apply_theme_light_sets_light_visuals() {
    let ctx = test_context();
    apply_theme(&ctx, Theme::Light, 14);
    assert!(
        !ctx.style_of(egui::Theme::Light).visuals.dark_mode,
        "light visuals applied"
    );
}

#[test]
fn test_apply_theme_dark_sets_dark_visuals() {
    let ctx = test_context();
    apply_theme(&ctx, Theme::Dark, 14);
    assert!(
        ctx.style_of(egui::Theme::Dark).visuals.dark_mode,
        "dark visuals applied"
    );
    assert!(
        !ctx.style_of(egui::Theme::Light).visuals.dark_mode,
        "light slot remains light when dark is active"
    );
}

#[test]
fn test_apply_theme_configures_both_slots_independently() {
    let ctx = test_context();
    apply_theme(&ctx, Theme::Light, 14);
    assert_eq!(
        ctx.style_of(egui::Theme::Light).visuals,
        visuals(&Palette::LIGHT, false)
    );
    assert_eq!(
        ctx.style_of(egui::Theme::Dark).visuals,
        visuals(&Palette::DARK, true)
    );
}

#[test]
fn test_theme_palettes_match_design_tokens() {
    assert_eq!(Palette::DARK.app_bg, Color32::from_rgb(0x12, 0x13, 0x15));
    assert_eq!(Palette::DARK.panel_bg, Color32::from_rgb(0x18, 0x1A, 0x1D));
    assert_eq!(Palette::DARK.input_bg, Color32::from_rgb(0x0F, 0x11, 0x13));
    assert_eq!(Palette::DARK.border, Color32::from_rgb(0x2A, 0x2E, 0x33));
    assert_eq!(
        Palette::DARK.text_primary,
        Color32::from_rgb(0xE6, 0xE8, 0xEB)
    );
    assert_eq!(
        Palette::DARK.text_secondary,
        Color32::from_rgb(0x9A, 0xA1, 0xA9)
    );
    assert_eq!(
        Palette::DARK.text_muted,
        Color32::from_rgb(0x76, 0x7E, 0x87)
    );
    assert_eq!(
        Palette::DARK.text_disabled,
        Color32::from_rgb(0x5F, 0x66, 0x6E)
    );
    assert_eq!(Palette::DARK.accent, Color32::from_rgb(0x4C, 0x9F, 0xFE));
    assert_eq!(
        Palette::DARK.accent_soft,
        Color32::from_rgba_unmultiplied(76, 159, 254, 36)
    );
    assert_eq!(
        Palette::DARK.destructive,
        Color32::from_rgb(0xE5, 0x6B, 0x6F)
    );
    assert_eq!(
        Palette::DARK.destructive_soft,
        Color32::from_rgba_unmultiplied(229, 107, 111, 36)
    );
    assert_eq!(
        Palette::DARK.slider_track,
        Color32::from_rgb(0x34, 0x3A, 0x42)
    );

    assert_eq!(Palette::LIGHT.app_bg, Color32::from_rgb(0xF4, 0xF5, 0xF7));
    assert_eq!(Palette::LIGHT.panel_bg, Color32::from_rgb(0xFF, 0xFF, 0xFF));
    assert_eq!(Palette::LIGHT.input_bg, Color32::from_rgb(0xF8, 0xF9, 0xFA));
    assert_eq!(Palette::LIGHT.border, Color32::from_rgb(0xD4, 0xD8, 0xDD));
    assert_eq!(
        Palette::LIGHT.text_primary,
        Color32::from_rgb(0x18, 0x1B, 0x20)
    );
    assert_eq!(
        Palette::LIGHT.text_secondary,
        Color32::from_rgb(0x52, 0x5A, 0x63)
    );
    assert_eq!(
        Palette::LIGHT.text_muted,
        Color32::from_rgb(0x6C, 0x75, 0x7D)
    );
    assert_eq!(
        Palette::LIGHT.text_disabled,
        Color32::from_rgb(0x8A, 0x93, 0x9C)
    );
    assert_eq!(Palette::LIGHT.accent, Color32::from_rgb(0x1D, 0x6F, 0xD6));
    assert_eq!(
        Palette::LIGHT.accent_soft,
        Color32::from_rgba_unmultiplied(29, 111, 214, 26)
    );
    assert_eq!(
        Palette::LIGHT.destructive,
        Color32::from_rgb(0xC9, 0x3B, 0x42)
    );
    assert_eq!(
        Palette::LIGHT.destructive_soft,
        Color32::from_rgba_unmultiplied(201, 59, 66, 26)
    );
    assert_eq!(
        Palette::LIGHT.slider_track,
        Color32::from_rgb(0xCB, 0xD2, 0xD9)
    );
}

#[test]
fn test_visuals_map_semantic_roles_for_both_themes() {
    for (palette, dark) in [(Palette::DARK, true), (Palette::LIGHT, false)] {
        let v = visuals(&palette, dark);
        assert_eq!(v.panel_fill, palette.panel_bg);
        assert_eq!(v.extreme_bg_color, palette.input_bg);
        assert_eq!(v.text_edit_bg_color, Some(palette.input_bg));
        assert_eq!(v.text_color(), palette.text_primary);
        assert_eq!(v.weak_text_color(), palette.text_secondary);
        assert_eq!(v.selection.bg_fill, palette.accent_soft);
        assert_eq!(v.error_fg_color, palette.destructive);
        assert_eq!(v.widgets.noninteractive.bg_stroke.color, palette.border);
        assert_eq!(v.widgets.active.bg_stroke.color, palette.accent);
    }
}

#[test]
fn test_slider_style_uses_theme_tokens_for_both_modes() {
    for palette in [Palette::DARK, Palette::LIGHT] {
        let mut style = egui::Style::default();
        configure_slider_style(&mut style, palette);

        assert_eq!(style.drag_value_text_style, TextStyle::Body);
        assert_eq!(style.visuals.selection.bg_fill, palette.accent);
        assert_eq!(style.visuals.selection.stroke.color, palette.panel_bg);
        assert_eq!(style.visuals.widgets.inactive.bg_fill, palette.slider_track);
        assert_eq!(style.visuals.widgets.hovered.bg_fill, palette.panel_bg);
        assert_eq!(style.visuals.widgets.active.bg_fill, palette.panel_bg);
        for widgets in [
            style.visuals.widgets.inactive,
            style.visuals.widgets.hovered,
            style.visuals.widgets.active,
        ] {
            assert_eq!(widgets.fg_stroke.color, palette.text_primary);
            assert_eq!(widgets.fg_stroke.width, 1.5);
        }
    }
}

#[test]
fn test_outlined_buttons_use_border_and_destructive_hover_tokens() {
    for palette in [Palette::DARK, Palette::LIGHT] {
        let mut neutral = egui::Style::default();
        configure_outlined_button_style(&mut neutral, palette, OutlinedButtonKind::Neutral);
        assert_eq!(neutral.visuals.widgets.inactive.bg_stroke.width, 1.0);
        assert_eq!(
            neutral.visuals.widgets.inactive.bg_stroke.color,
            palette.border
        );
        assert_eq!(neutral.visuals.widgets.inactive.corner_radius.nw, 2);
        assert_eq!(
            neutral.visuals.widgets.hovered.bg_stroke.color,
            palette.accent
        );
        assert_eq!(
            neutral.visuals.widgets.hovered.weak_bg_fill,
            palette.accent_soft
        );
        assert_eq!(
            neutral.visuals.widgets.active.bg_stroke.color,
            palette.accent
        );

        let mut destructive = egui::Style::default();
        configure_outlined_button_style(&mut destructive, palette, OutlinedButtonKind::Destructive);
        assert_eq!(
            destructive.visuals.widgets.inactive.bg_stroke.color,
            palette.border
        );
        assert_eq!(
            destructive.visuals.widgets.hovered.bg_stroke.color,
            palette.destructive
        );
        assert_eq!(
            destructive.visuals.widgets.hovered.weak_bg_fill,
            palette.destructive_soft
        );
        assert_eq!(
            destructive.visuals.widgets.hovered.fg_stroke.color,
            palette.destructive
        );
        assert_eq!(
            destructive.visuals.widgets.active.bg_stroke.color,
            palette.destructive
        );
    }
}

#[test]
fn test_outlined_input_uses_border_and_accent_focus_tokens() {
    for palette in [Palette::DARK, Palette::LIGHT] {
        let mut style = egui::Style::default();
        configure_outlined_text_input_style(&mut style, palette);

        assert_eq!(style.visuals.widgets.inactive.bg_stroke.width, 1.0);
        assert_eq!(
            style.visuals.widgets.inactive.bg_stroke.color,
            palette.border
        );
        assert_eq!(
            style.visuals.widgets.hovered.bg_stroke.color,
            palette.accent
        );
        assert_eq!(style.visuals.widgets.active.bg_stroke.color, palette.accent);
        assert_eq!(style.visuals.widgets.inactive.corner_radius.nw, 2);
    }
}

#[test]
fn test_font_size_readout_digits_have_tabular_advance_widths() {
    let ctx = test_context();
    apply_theme(&ctx, Theme::Light, 14);
    let font = ctx
        .style_of(egui::Theme::Light)
        .text_styles
        .get(&TextStyle::Body)
        .cloned()
        .expect("body font configured");
    ctx.fonts_mut(|fonts| {
        let mut width = |text: &str| {
            fonts
                .layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE)
                .size()
                .x
        };
        assert_eq!(width("11"), width("22"));
        assert_eq!(width("1234"), width("5678"));
    });
}

#[test]
fn test_theme_segments_step_and_wrap() {
    assert_eq!(step_theme(Theme::System, 1), Theme::Light);
    assert_eq!(step_theme(Theme::Light, 1), Theme::Dark);
    assert_eq!(step_theme(Theme::Dark, 1), Theme::System);
    assert_eq!(step_theme(Theme::System, -1), Theme::Dark);
    assert_eq!(step_theme(Theme::Light, -1), Theme::System);
}

#[test]
fn test_theme_selector_falls_back_only_when_width_is_constrained() {
    assert!(!use_theme_dropdown(180.0, 180.0));
    assert!(!use_theme_dropdown(180.0, 240.0));
    assert!(use_theme_dropdown(180.0, 179.0));
}

#[test]
fn test_apply_theme_system_resolves_without_panic() {
    let ctx = test_context();
    // Headless context has no system theme — resolves to light.
    apply_theme(&ctx, Theme::System, 14);
    let dark = ctx.style_of(egui::Theme::Light).visuals.dark_mode;
    assert!(!dark, "unknown system theme falls back to light");
}

#[test]
fn test_font_size_applied_to_text_styles() {
    let ctx = test_context();
    apply_theme(&ctx, Theme::Light, 20);
    let style = ctx.style_of(egui::Theme::Light);
    let body = style.text_styles.get(&TextStyle::Body).unwrap();
    assert_eq!(body.size, 20.0);
    assert_eq!(body.family, FontFamily::Proportional);
    let mono = style.text_styles.get(&TextStyle::Monospace).unwrap();
    assert_eq!(mono.family, FontFamily::Monospace);
}

#[test]
fn test_settings_page_labels() {
    let labels: Vec<&str> = SettingsPage::ALL.iter().map(|p| p.label()).collect();
    assert_eq!(
        labels,
        vec![
            "General",
            "Appearance",
            "Indexed Folders",
            "Ignored Patterns",
            "File Formats",
            "Index",
            "About"
        ]
    );
}

#[test]
fn test_initial_view_empty_without_folders() {
    let (app, _tmp) = setup_test_app();
    assert_eq!(app.view, View::Empty, "no folders → empty view");
}

#[test]
fn test_initial_view_main_with_folders() {
    let (mut app, tmp) = setup_test_app();
    let folder = tmp.path().join("docs");
    std::fs::create_dir_all(&folder).unwrap();
    app.service.add_folder(&folder).unwrap();

    let app = GlintApp::with_service(app.service);
    assert_eq!(app.view, View::Main, "configured folders → main view");
}

#[test]
fn test_theme_change_via_settings_marks_reapply() {
    let (mut app, _tmp) = setup_test_app();
    run_ui(&mut app, 1);
    assert!(
        app.applied_theme.is_some(),
        "theme applied during first frame"
    );

    // Simulate the Appearance page clicking Dark.
    app.service.set_theme(Theme::Dark).unwrap();
    app.applied_theme = None;
    run_ui(&mut app, 1);
    assert_eq!(
        app.applied_theme,
        Some((Theme::Dark, app.service.config().clamped_font_size()))
    );
}
