//! Settings view (full-window in-app overlay).
//!
//! Sidebar page list + content pages, replacing the old GTK settings
//! window. Esc or the Back button returns to the main/empty view.

use std::path::PathBuf;

use eframe::egui::{
    self, Align, Align2, CornerRadius, FocusDirection, FontId, Key, Layout, Modifiers,
    PointerButton, RichText, Sense, Stroke, StrokeKind, TextStyle, WidgetInfo,
};

use crate::app::{GlintApp, IndexJob, SettingsPage, View};
use crate::search::query_eligible;
use crate::theme::Palette;
use glintindex_core::Theme;

/// Application version from Cargo.toml at compile time.
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Application name from Cargo.toml at compile time.
const APP_NAME: &str = env!("CARGO_PKG_NAME");
/// Application description from Cargo.toml at compile time.
const APP_DESCRIPTION: &str = env!("CARGO_PKG_DESCRIPTION");
/// Rust compiler version at compile time.
const RUST_VERSION: &str = env!("CARGO_PKG_RUST_VERSION");
/// Application license from Cargo.toml at compile time.
const APP_LICENSE: &str = env!("CARGO_PKG_LICENSE");

/// Minimum allowed font size.
pub(crate) const FONT_SIZE_MIN: i32 = 8;
/// Maximum allowed font size.
pub(crate) const FONT_SIZE_MAX: i32 = 32;

/// Draws the settings view.
pub fn show(app: &mut GlintApp, ui: &mut egui::Ui) {
    egui::Panel::top("settings_header").show(ui, |ui| {
        ui.horizontal(|ui| {
            if ui.button("Back").clicked() {
                app.leave_settings();
            }
            ui.heading("Settings");
        });
    });

    egui::Panel::left("settings_nav")
        .resizable(false)
        .exact_size(nav_panel_width(ui))
        .show(ui, |ui| {
            for page in SettingsPage::ALL {
                if ui
                    .selectable_label(app.settings_page == page, page.label())
                    .clicked()
                {
                    app.settings_page = page;
                    if page == SettingsPage::Index {
                        app.refresh_statistics();
                    }
                    if page != SettingsPage::Appearance {
                        // Clicking a nav item while a font change is
                        // pending counts as "clicked outside": apply it.
                        app.commit_font_size();
                    }
                }
            }
        });

    let palette = Palette::of(ui);
    let frame = egui::Frame::central_panel(ui.style()).fill(palette.app_bg);
    egui::CentralPanel::default().frame(frame).show(ui, |ui| {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            app.discard_font_size();
            app.leave_settings();
            return;
        }
        egui::ScrollArea::vertical().show(ui, |ui| match app.settings_page {
            SettingsPage::General => general_page(app, ui),
            SettingsPage::Appearance => appearance_page(app, ui),
            SettingsPage::IndexedFolders => indexed_folders_page(app, ui),
            SettingsPage::IgnoredFolders => ignored_folders_page(app, ui),
            SettingsPage::FileFormats => file_formats_page(app, ui),
            SettingsPage::Index => index_page(app, ui),
            SettingsPage::About => about_page(ui),
        });
    });
}

/// Page title + separator.
fn page_header(ui: &mut egui::Ui, title: &str) {
    ui.heading(title);
    ui.separator();
}

/// Width of the settings sidebar for the current body font.
///
/// Sized to fit the longest page label on one line (button frame padding
/// included), so labels never wrap even at the maximum font size (32).
/// The panel is non-resizable with an exact size, so the width tracks
/// font-size changes live in both directions.
fn nav_panel_width(ui: &egui::Ui) -> f32 {
    let style = ui.style();
    let font_id = style
        .text_styles
        .get(&egui::TextStyle::Body)
        .cloned()
        .unwrap_or_else(|| egui::FontId::proportional(14.0));
    // Horizontal room inside a selectable row: frame padding on both
    // sides, plus slack for the selected-frame stroke/expansion.
    let row_padding = style.spacing.button_padding.x * 2.0 + 12.0;
    let widest = SettingsPage::ALL
        .iter()
        .map(|page| measure_label_width(ui, page.label(), &font_id))
        .fold(0.0, f32::max);
    (widest + row_padding).clamp(220.0, 420.0)
}

/// No-wrap pixel width of `text` rendered with `font_id`.
fn measure_label_width(ui: &egui::Ui, text: &str, font_id: &egui::FontId) -> f32 {
    let color = Palette::of(ui).text_primary;
    ui.ctx()
        .fonts_mut(|fonts| fonts.layout_no_wrap(text.to_owned(), font_id.clone(), color))
        .size()
        .x
}

/// Label-value info row.
fn info_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.label(RichText::new(label).weak().small());
    ui.add(egui::Label::new(value).selectable(true).wrap());
    ui.add_space(6.0);
}

// ── General ────────────────────────────────────────────────────

/// iOS-style toggle switch bound to `on`; flips it on click.
///
/// The knob position is animated with [`egui::Context::animate_bool`].
fn toggle_switch(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let size = egui::vec2(40.0, 22.0);
    let (rect, mut response) = ui.allocate_exact_size(size, egui::Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }

    let palette = Palette::of(ui);
    let rounding = rect.height() / 2.0;
    let track = if *on { palette.accent } else { palette.border };
    ui.painter().rect_filled(rect, rounding, track);

    // Knob diameter is height-4; center travels width - height total.
    let travel = rect.width() - rect.height();
    let t = ui.ctx().animate_bool(response.id, *on);
    let cx = rect.left() + 2.0 + (rect.height() - 4.0) / 2.0 + t * travel.max(0.0);
    let knob_color = if *on {
        palette.panel_bg
    } else {
        palette.text_primary
    };
    ui.painter().circle_filled(
        egui::pos2(cx, rect.center().y),
        (rect.height() - 4.0) / 2.0,
        knob_color,
    );

    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn general_page(app: &mut GlintApp, ui: &mut egui::Ui) {
    page_header(ui, "General");
    let config_display = app
        .service
        .config()
        .index_directory
        .parent()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "(not available)".to_string());
    let index_display = app.service.index_path().display().to_string();

    info_row(ui, "Application", APP_NAME);
    info_row(ui, "Version", APP_VERSION);
    info_row(ui, "Config Directory", &config_display);
    info_row(ui, "Index Directory", &index_display);

    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);

    ui.label(RichText::new("Search").strong());
    let before = app.service.config().fuzzy_search;
    let mut fuzzy = before;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label("Fuzzy search (typo tolerance)");
            ui.weak("Tolerates single-character typos in searches.");
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            toggle_switch(ui, &mut fuzzy);
        });
    });
    if fuzzy != before {
        let _ = app.service.set_fuzzy_search(fuzzy);
        // Reflect the new mode on an active search immediately.
        if query_eligible(&app.query) {
            app.dispatch_search();
        }
    }
}

// ── Appearance ─────────────────────────────────────────────────

const THEME_OPTIONS: [(Theme, &str); 3] = [
    (Theme::System, "System"),
    (Theme::Light, "Light"),
    (Theme::Dark, "Dark"),
];

/// Index of `theme` in the theme selector.
fn theme_index(theme: Theme) -> usize {
    THEME_OPTIONS
        .iter()
        .position(|(candidate, _)| *candidate == theme)
        .unwrap_or(0)
}

/// Steps through theme options, wrapping at both ends.
pub(crate) fn step_theme(current: Theme, delta: i8) -> Theme {
    let len = THEME_OPTIONS.len() as i8;
    let next = (theme_index(current) as i8 + delta).rem_euclid(len) as usize;
    THEME_OPTIONS[next].0
}

/// Whether the segmented theme control should fall back to a dropdown.
pub(crate) fn use_theme_dropdown(required_width: f32, available_width: f32) -> bool {
    required_width > available_width
}

/// Draws the theme selector, returning a newly selected theme.
fn theme_selector(ui: &mut egui::Ui, current: Theme) -> Option<Theme> {
    let palette = Palette::of(ui);
    let font_id = ui
        .style()
        .text_styles
        .get(&TextStyle::Body)
        .cloned()
        .unwrap_or_else(|| FontId::proportional(14.0));

    let mut widest = 0.0_f32;
    let mut tallest = 0.0_f32;
    for (_, label) in THEME_OPTIONS {
        let galley =
            ui.painter()
                .layout_no_wrap(label.to_owned(), font_id.clone(), palette.text_primary);
        widest = widest.max(galley.size().x);
        tallest = tallest.max(galley.size().y);
    }

    let segment_padding = 12.0;
    let segment_width = (widest + segment_padding * 2.0).max(64.0);
    let height = ui
        .spacing()
        .interact_size
        .y
        .max(tallest + ui.spacing().button_padding.y * 2.0);
    let required_width = segment_width * THEME_OPTIONS.len() as f32;

    if use_theme_dropdown(required_width, ui.available_width()) {
        return theme_dropdown(ui, current);
    }

    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(required_width, height), Sense::click());

    let focus_state_id = response.id.with("focus_visible");
    let mut focus_visible = ui
        .data(|data| data.get_temp::<bool>(focus_state_id))
        .unwrap_or(false);
    if response.gained_focus() {
        focus_visible = response
            .focused_via()
            .is_some_and(|direction| direction != FocusDirection::None);
    }
    if response.lost_focus() {
        focus_visible = false;
    }

    let mut displayed = current;
    let mut selected = None;

    if response.has_focus() {
        let previous = ui.input_mut(|input| {
            input.consume_key(Modifiers::NONE, Key::ArrowLeft)
                || input.consume_key(Modifiers::NONE, Key::ArrowUp)
        });
        let next = ui.input_mut(|input| {
            input.consume_key(Modifiers::NONE, Key::ArrowRight)
                || input.consume_key(Modifiers::NONE, Key::ArrowDown)
        });
        let first = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Home));
        let last = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::End));

        if previous || next || first || last {
            displayed = if first {
                THEME_OPTIONS[0].0
            } else if last {
                THEME_OPTIONS[THEME_OPTIONS.len() - 1].0
            } else if previous {
                step_theme(displayed, -1)
            } else {
                step_theme(displayed, 1)
            };
            selected = Some(displayed);
            focus_visible = true;
        }
    }

    if response.clicked_by(PointerButton::Primary) {
        if let Some(pointer) = response.interact_pointer_pos() {
            let index = (((pointer.x - rect.left()) / segment_width).floor() as usize)
                .min(THEME_OPTIONS.len() - 1);
            displayed = THEME_OPTIONS[index].0;
            selected = Some(displayed);
        }
        response.request_focus();
        focus_visible = false;
    }

    if !response.has_focus() {
        focus_visible = false;
    }
    ui.data_mut(|data| data.insert_temp(focus_state_id, focus_visible));

    let selected_index = theme_index(displayed);
    response.widget_info(|| {
        WidgetInfo::selected(
            egui::Role::RadioButton,
            true,
            true,
            THEME_OPTIONS[selected_index].1,
        )
    });

    let hovered_index = response.hover_pos().map(|pointer| {
        (((pointer.x - rect.left()) / segment_width).floor() as usize).min(THEME_OPTIONS.len() - 1)
    });
    let painter = ui.painter();
    let outer_radius = CornerRadius::same(2);

    for (index, (theme, label)) in THEME_OPTIONS.iter().enumerate() {
        let segment_rect = egui::Rect::from_min_max(
            egui::pos2(rect.left() + segment_width * index as f32, rect.top()),
            egui::pos2(
                rect.left() + segment_width * (index + 1) as f32,
                rect.bottom(),
            ),
        );
        let radius = segment_radius(index, outer_radius);
        let is_selected = *theme == displayed;
        painter.rect_filled(segment_rect, radius, palette.panel_bg);
        if is_selected {
            painter.rect_filled(segment_rect, radius, palette.accent_soft);
        } else if hovered_index == Some(index) {
            painter.rect_filled(segment_rect, radius, palette.input_bg);
        }

        let text_color = if is_selected || hovered_index == Some(index) {
            palette.text_primary
        } else {
            palette.text_secondary
        };
        painter.text(
            segment_rect.center(),
            Align2::CENTER_CENTER,
            *label,
            font_id.clone(),
            text_color,
        );
    }

    painter.rect_stroke(
        rect,
        outer_radius,
        Stroke::new(1.0, palette.border),
        StrokeKind::Inside,
    );
    for index in 1..THEME_OPTIONS.len() {
        let x = rect.left() + segment_width * index as f32;
        painter.rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(x - 0.5, rect.top() + 1.0),
                egui::pos2(x + 0.5, rect.bottom() - 1.0),
            ),
            0.0,
            palette.border,
        );
    }

    let selected_rect = segment_rect(rect, selected_index, segment_width);
    let selected_radius = segment_radius(selected_index, outer_radius);
    painter.rect_stroke(
        selected_rect,
        selected_radius,
        Stroke::new(1.0, palette.accent),
        StrokeKind::Inside,
    );

    if response.has_focus() && focus_visible {
        painter.rect_stroke(
            selected_rect.expand(2.0),
            selected_radius,
            Stroke::new(2.0, palette.accent),
            StrokeKind::Middle,
        );
    }

    selected
}

fn segment_rect(rect: egui::Rect, index: usize, segment_width: f32) -> egui::Rect {
    egui::Rect::from_min_max(
        egui::pos2(rect.left() + segment_width * index as f32, rect.top()),
        egui::pos2(
            rect.left() + segment_width * (index + 1) as f32,
            rect.bottom(),
        ),
    )
}

fn segment_radius(index: usize, outer: CornerRadius) -> CornerRadius {
    match index {
        0 => CornerRadius {
            nw: outer.nw,
            sw: outer.sw,
            ..CornerRadius::ZERO
        },
        _ if index == THEME_OPTIONS.len() - 1 => CornerRadius {
            ne: outer.ne,
            se: outer.se,
            ..CornerRadius::ZERO
        },
        _ => CornerRadius::ZERO,
    }
}

/// Narrow-width fallback for the theme selector.
fn theme_dropdown(ui: &mut egui::Ui, current: Theme) -> Option<Theme> {
    let palette = Palette::of(ui);
    let mut choice = current;
    let mut selected = None;

    ui.scope(|ui| {
        let visuals = &mut ui.style_mut().visuals;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, palette.border);
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, palette.accent);
        visuals.widgets.active.bg_stroke = Stroke::new(2.0, palette.accent);
        visuals.widgets.open.bg_stroke = Stroke::new(1.0, palette.border);
        for widget in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            widget.corner_radius = CornerRadius::same(2);
        }

        egui::ComboBox::from_id_salt("theme_selector")
            .selected_text(
                RichText::new(THEME_OPTIONS[theme_index(current)].1).text_style(TextStyle::Body),
            )
            .show_ui(ui, |ui| {
                for (theme, label) in THEME_OPTIONS {
                    if ui
                        .selectable_value(
                            &mut choice,
                            theme,
                            RichText::new(label).text_style(TextStyle::Body),
                        )
                        .clicked()
                    {
                        selected = Some(theme);
                    }
                }
            });
    });

    selected
}

fn appearance_page(app: &mut GlintApp, ui: &mut egui::Ui) {
    page_header(ui, "Appearance");

    ui.label(RichText::new("Theme").strong());
    let current = app.service.config().theme;
    if let Some(theme) = theme_selector(ui, current) {
        let _ = app.service.set_theme(theme);
        app.applied_theme = None;
    }

    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);

    ui.label(RichText::new("Font Size").strong());
    let current = app.service.config().clamped_font_size() as i32;
    let mut size = app.font_size_draft.unwrap_or(current);
    let slider = crate::theme::slider_scope(ui, |ui| {
        ui.add(
            egui::Slider::new(&mut size, FONT_SIZE_MIN..=FONT_SIZE_MAX)
                .text("Application font size (8–32)")
                .trailing_fill(true),
        )
    });
    if slider.changed() {
        // Stage only: the slider and value box show the draft live,
        // but the font is applied on release / Enter / click-outside.
        app.stage_font_size(size);
    }
    let escaped = ui.input(|i| i.key_pressed(egui::Key::Escape));
    if (slider.drag_stopped() || slider.lost_focus()) && !escaped {
        app.commit_font_size();
    } else if app.font_size_draft.is_some()
        && !slider.has_focus()
        && !slider.dragged()
        && !slider.changed()
    {
        // Self-heal: a draft from an interaction that ended without a
        // release/blur event (e.g. an aborted drag) applies now.
        app.commit_font_size();
    }
}

// ── Indexed Folders ────────────────────────────────────────────

pub(crate) const INDEXED_ROW_PATH_ACTION_GAP: f32 = 16.0;
pub(crate) const INDEXED_ROW_TAG_PATH_GAP: f32 = 8.0;
pub(crate) const INDEXED_ROW_ACTION_GAP: f32 = 8.0;
pub(crate) const INDEXED_ROW_PATH_TRAILING_INSET: f32 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ListRowMetrics {
    pub(crate) left_width: f32,
    pub(crate) path_width: f32,
    pub(crate) label_width: f32,
}

/// Computes the horizontal regions of a settings list row, keeping an
/// explicit clearance between content and the right-aligned actions.
pub(crate) fn list_row_metrics(
    row_width: f32,
    action_width: f32,
    leading_width: f32,
    leading_gap: f32,
) -> ListRowMetrics {
    let left_width = (row_width - action_width - INDEXED_ROW_PATH_ACTION_GAP).max(0.0);
    let path_width = (left_width - leading_width - leading_gap).max(0.0);
    let label_width = (path_width - INDEXED_ROW_PATH_TRAILING_INSET).max(0.0);
    ListRowMetrics {
        left_width,
        path_width,
        label_width,
    }
}

/// Computes the horizontal regions of an indexed-folder row.
pub(crate) fn indexed_row_metrics(
    row_width: f32,
    action_width: f32,
    tag_width: f32,
) -> ListRowMetrics {
    list_row_metrics(row_width, action_width, tag_width, INDEXED_ROW_TAG_PATH_GAP)
}

/// Computes the horizontal regions of an ignored-pattern row.
pub(crate) fn ignored_row_metrics(row_width: f32, action_width: f32) -> ListRowMetrics {
    list_row_metrics(row_width, action_width, 0.0, 0.0)
}

fn indexed_folders_page(app: &mut GlintApp, ui: &mut egui::Ui) {
    page_header(ui, "Indexed Folders");
    let palette = Palette::of(ui);

    if crate::theme::outlined_button(
        ui,
        "Add Folder…",
        crate::theme::OutlinedButtonKind::Neutral,
        None,
    )
    .clicked()
        && let Some(path) = rfd::FileDialog::new()
            .set_title("Select Folder to Index")
            .pick_folder()
    {
        match app.service.add_folder(&path) {
            Ok(()) => app.indexed_folder_error = None,
            Err(error) => {
                tracing::warn!(
                    target: "glintindex::gui",
                    path = %path.display(),
                    error = %error,
                    "add folder failed"
                );
                app.indexed_folder_error = Some(error.to_string());
            }
        }
    }

    if let Some(error) = &app.indexed_folder_error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }
    ui.add_space(8.0);

    let folders: Vec<(PathBuf, bool)> = app
        .service
        .indexed_folders()
        .iter()
        .map(|f| (f.path.clone(), f.enabled))
        .collect();

    if folders.is_empty() {
        ui.weak("No folders configured yet.");
        return;
    }

    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
        for (path, enabled) in folders {
            let path_display = path.display().to_string();
            let row_width = ui.available_width();
            let toggle_width = outlined_action_width(ui, "Disable", palette)
                .max(outlined_action_width(ui, "Enable", palette));
            let remove_width = outlined_action_width(ui, "Remove", palette);
            let action_width = toggle_width + INDEXED_ROW_ACTION_GAP + remove_width;
            let (tag_width, tag_height) = status_tag_size(ui, palette);
            let metrics = indexed_row_metrics(row_width, action_width, tag_width);
            let row_height = ui
                .spacing()
                .interact_size
                .y
                .max(ui.text_style_height(&TextStyle::Monospace))
                .max(tag_height)
                + 12.0;

            let row = ui.allocate_ui_with_layout(
                egui::vec2(row_width, row_height),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(metrics.left_width, row_height),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            status_tag(ui, enabled, tag_width, tag_height, palette);
                            ui.add_space(INDEXED_ROW_TAG_PATH_GAP);

                            if metrics.path_width > 0.0 {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(metrics.path_width, row_height),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        let clip_rect = ui.max_rect();
                                        ui.set_clip_rect(clip_rect);
                                        ui.add_sized(
                                            [metrics.label_width, row_height],
                                            egui::Label::new(
                                                RichText::new(path_display.clone())
                                                    .text_style(TextStyle::Monospace)
                                                    .color(palette.text_primary),
                                            )
                                            .truncate()
                                            .selectable(true),
                                        )
                                        .on_hover_text(path_display.clone());
                                    },
                                );
                            }
                        },
                    );

                    ui.add_space(INDEXED_ROW_PATH_ACTION_GAP);

                    ui.allocate_ui_with_layout(
                        egui::vec2(action_width, row_height),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            if crate::theme::outlined_button(
                                ui,
                                "Remove",
                                crate::theme::OutlinedButtonKind::Destructive,
                                Some(remove_width),
                            )
                            .clicked()
                            {
                                match app.service.remove_folder(&path) {
                                    Ok(()) => app.indexed_folder_error = None,
                                    Err(error) => {
                                        app.indexed_folder_error = Some(error.to_string())
                                    }
                                }
                            }

                            ui.add_space(INDEXED_ROW_ACTION_GAP);

                            let toggle_label = if enabled { "Disable" } else { "Enable" };
                            if crate::theme::outlined_button(
                                ui,
                                toggle_label,
                                crate::theme::OutlinedButtonKind::Neutral,
                                Some(toggle_width),
                            )
                            .clicked()
                            {
                                let result = if enabled {
                                    app.service.disable_folder(&path)
                                } else {
                                    app.service.enable_folder(&path)
                                };
                                match result {
                                    Ok(()) => app.indexed_folder_error = None,
                                    Err(error) => {
                                        app.indexed_folder_error = Some(error.to_string())
                                    }
                                }
                            }
                        },
                    );
                },
            );

            let rect = row.response.rect;
            ui.painter().rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(rect.left(), rect.bottom() - 1.0),
                    egui::pos2(rect.right(), rect.bottom()),
                ),
                0.0,
                palette.border,
            );
        }
    });

    ui.add_space(8.0);
    ui.weak("Changes are saved immediately.");
}

/// Width needed for an outlined action button to keep its label on one line.
fn outlined_action_width(ui: &egui::Ui, label: &str, palette: Palette) -> f32 {
    let font = ui
        .style()
        .text_styles
        .get(&TextStyle::Button)
        .cloned()
        .unwrap_or_else(|| FontId::proportional(13.0));
    let text_width = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, palette.text_primary)
        .size()
        .x;
    text_width + ui.spacing().button_padding.x * 2.0 + 4.0
}

/// Fixed dimensions for the enabled/disabled status tag.
fn status_tag_size(ui: &egui::Ui, palette: Palette) -> (f32, f32) {
    let font = ui
        .style()
        .text_styles
        .get(&TextStyle::Small)
        .cloned()
        .unwrap_or_else(|| FontId::proportional(12.0));
    let width = ["Enabled", "Disabled"]
        .into_iter()
        .map(|label| {
            ui.painter()
                .layout_no_wrap(label.to_owned(), font.clone(), palette.text_primary)
                .size()
                .x
        })
        .fold(0.0_f32, f32::max)
        + 12.0;
    let height = ui.text_style_height(&TextStyle::Small) + 4.0;
    (width, height)
}

/// Draws the compact status tag shown at the start of a folder row.
fn status_tag(ui: &mut egui::Ui, enabled: bool, width: f32, height: f32, palette: Palette) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    let (label, fill, border, text_color) = if enabled {
        (
            "Enabled",
            palette.accent_soft,
            palette.accent,
            palette.text_primary,
        )
    } else {
        (
            "Disabled",
            palette.input_bg,
            palette.border,
            palette.text_secondary,
        )
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(1),
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let font = ui
        .style()
        .text_styles
        .get(&TextStyle::Small)
        .cloned()
        .unwrap_or_else(|| FontId::proportional(12.0));
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        text_color,
    );
}

// ── Ignored Patterns ───────────────────────────────────────────

fn ignored_folders_page(app: &mut GlintApp, ui: &mut egui::Ui) {
    page_header(ui, "Ignored Patterns");
    let palette = Palette::of(ui);

    ui.weak(
        "Exclude files or directories by name at any depth. Wildcards are supported: \
         .* matches hidden names, *.tmp matches temporary files, and a trailing / \
         restricts a pattern to directories (for example .*/).",
    );
    ui.add_space(8.0);

    let mut submit = false;
    ui.horizontal(|ui| {
        let response = crate::theme::outlined_text_input(
            ui,
            &mut app.ignored_pattern_draft,
            "Name or wildcard pattern, e.g. .*",
        );
        submit |= response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        submit |= crate::theme::outlined_button(
            ui,
            "Add",
            crate::theme::OutlinedButtonKind::Neutral,
            None,
        )
        .clicked();
    });
    if submit {
        let input = app.ignored_pattern_draft.trim().to_string();
        if input.is_empty() {
            app.ignored_pattern_error = Some("Enter a name or pattern to ignore.".to_string());
        } else {
            match app.service.add_ignored_folder(input) {
                Ok(()) => {
                    app.ignored_pattern_draft.clear();
                    app.ignored_pattern_error = None;
                }
                Err(err) => app.ignored_pattern_error = Some(err.to_string()),
            }
        }
    }
    if let Some(error) = &app.ignored_pattern_error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }

    ui.add_space(8.0);

    let names: Vec<String> = app.service.ignored_folders().to_vec();
    if names.is_empty() {
        ui.weak("No ignore patterns configured.");
        return;
    }

    let remove_width = outlined_action_width(ui, "Remove", palette);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
        for name in names {
            let row_width = ui.available_width();
            let metrics = ignored_row_metrics(row_width, remove_width);
            let row_height = ui
                .spacing()
                .interact_size
                .y
                .max(ui.text_style_height(&TextStyle::Monospace))
                + 12.0;

            let row = ui.allocate_ui_with_layout(
                egui::vec2(row_width, row_height),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(metrics.left_width, row_height),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            if metrics.path_width > 0.0 {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(metrics.path_width, row_height),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        let clip_rect = ui.max_rect();
                                        ui.set_clip_rect(clip_rect);
                                        ui.add_sized(
                                            [metrics.label_width, row_height],
                                            egui::Label::new(
                                                RichText::new(name.clone())
                                                    .text_style(TextStyle::Monospace)
                                                    .color(palette.text_primary),
                                            )
                                            .truncate()
                                            .selectable(true),
                                        )
                                        .on_hover_text(name.clone());
                                    },
                                );
                            }
                        },
                    );

                    ui.add_space(INDEXED_ROW_PATH_ACTION_GAP);

                    ui.allocate_ui_with_layout(
                        egui::vec2(remove_width, row_height),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            if crate::theme::outlined_button(
                                ui,
                                "Remove",
                                crate::theme::OutlinedButtonKind::Destructive,
                                Some(remove_width),
                            )
                            .clicked()
                            {
                                match app.service.remove_ignored_folder(&name) {
                                    Ok(()) => app.ignored_pattern_error = None,
                                    Err(err) => app.ignored_pattern_error = Some(err.to_string()),
                                }
                            }
                        },
                    );
                },
            );

            let rect = row.response.rect;
            ui.painter().rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(rect.left(), rect.bottom() - 1.0),
                    egui::pos2(rect.right(), rect.bottom()),
                ),
                0.0,
                palette.border,
            );
        }
    });

    ui.add_space(8.0);
    ui.weak("Changes are saved immediately and apply on the next index scan.");
}

// ── File Formats ───────────────────────────────────────────────

fn file_formats_page(app: &mut GlintApp, ui: &mut egui::Ui) {
    page_header(ui, "File Formats");

    ui.weak(
        "Choose which file extensions have their contents indexed. All non-ignored \
         files remain searchable by filename and path. Custom extensions are read \
         as plain text when they contain text.",
    );
    ui.weak("Changes apply on the next indexing run.");
    ui.add_space(8.0);

    let enabled = app.service.indexed_extensions().to_vec();
    let supported = app.service.supported_extensions();

    ui.horizontal(|ui| {
        if ui.button("Reset to Defaults").clicked() {
            match app.service.reset_indexed_extensions() {
                Ok(()) => app.format_error = None,
                Err(err) => app.format_error = Some(err.to_string()),
            }
        }
        let can_index = app.service.has_enabled_folders() && !app.service.is_indexing();
        if crate::theme::add_enabled(ui, can_index, egui::Button::new("Re-index Now")).clicked() {
            app.start_index_job(IndexJob::IndexAll);
        }
        if app.service.is_indexing() {
            ui.spinner();
            ui.label("Indexing…");
        }
    });

    ui.add_space(8.0);
    ui.label(RichText::new("Add custom format").strong());
    let mut submit = false;
    ui.horizontal(|ui| {
        let response =
            crate::theme::text_input(ui, &mut app.format_extension_draft, "Extension, e.g. tex");
        submit |= response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        submit |= ui.button("Add").clicked();
    });
    if submit {
        let input = app.format_extension_draft.trim().to_string();
        if input.is_empty() {
            app.format_error = Some("Enter an extension to add.".to_string());
        } else {
            match app.service.add_indexed_extension(&input) {
                Ok(()) => {
                    app.format_extension_draft.clear();
                    app.format_error = None;
                }
                Err(err) => app.format_error = Some(err.to_string()),
            }
        }
    }
    if let Some(error) = &app.format_error {
        ui.colored_label(ui.visuals().error_fg_color, error);
    }

    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);
    ui.label(RichText::new(format!("Content formats ({})", enabled.len())).strong());
    if enabled.is_empty() {
        ui.weak("No content formats enabled — files are searchable by filename/path only.");
    }
    let custom: Vec<&String> = enabled
        .iter()
        .filter(|extension| !supported.iter().any(|ext| ext == *extension))
        .collect();
    if custom.is_empty() {
        ui.weak("No custom formats. Add one above or choose built-in formats below.");
    } else {
        for extension in custom {
            ui.horizontal(|ui| {
                ui.label(format!("{extension}  (custom, plain text)"));
                if crate::theme::destructive_hover_small_button(ui, "Remove").clicked() {
                    match app.service.remove_indexed_extension(extension) {
                        Ok(()) => app.format_error = None,
                        Err(err) => app.format_error = Some(err.to_string()),
                    }
                }
            });
        }
    }

    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);
    ui.label(RichText::new("Built-in formats").strong());
    ui.weak("Check the formats whose contents should be indexed.");
    ui.add_space(4.0);

    let mut toggle: Option<(String, bool)> = None;
    egui::Grid::new("file_formats_grid")
        .num_columns(4)
        .spacing([18.0, 4.0])
        .show(ui, |ui| {
            for (index, extension) in supported.iter().enumerate() {
                let mut checked = enabled.iter().any(|ext| ext == extension);
                if crate::theme::checkbox(ui, &mut checked, extension).changed() {
                    toggle = Some((extension.clone(), checked));
                }
                if (index + 1) % 4 == 0 {
                    ui.end_row();
                }
            }
        });

    if let Some((extension, enable)) = toggle {
        let result = if enable {
            app.service.add_indexed_extension(&extension)
        } else {
            app.service.remove_indexed_extension(&extension)
        };
        app.format_error = result.err().map(|err| err.to_string());
    }

    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);
    ui.label(RichText::new("Image metadata").strong());
    let available = glintindex_core::image_metadata_available();
    let mut extract = app.service.extract_image_metadata();
    let checkbox = if available {
        crate::theme::checkbox(ui, &mut extract, "Extract EXIF metadata from images")
    } else {
        crate::theme::disabled_scope(ui, |ui| {
            ui.checkbox(&mut extract, "Extract EXIF metadata from images")
        })
    };
    if checkbox.changed() {
        match app.service.set_extract_image_metadata(extract) {
            Ok(()) => app.format_error = None,
            Err(err) => app.format_error = Some(err.to_string()),
        }
    }
    if available {
        ui.weak(
            "Indexes safe descriptive fields such as dimensions, camera make/model, \
             capture date, description, and software. GPS coordinates and personal \
             identifiers are never extracted. Re-index images after changing this.",
        );
    } else {
        ui.weak("Image metadata extraction is not available in this build.");
    }

    ui.add_space(8.0);
    ui.weak("Changes are saved immediately.");
}

// ── Index ──────────────────────────────────────────────────────

fn index_page(app: &mut GlintApp, ui: &mut egui::Ui) {
    page_header(ui, "Index");

    let mut auto = app.service.config().index_on_startup;
    if crate::theme::checkbox(ui, &mut auto, "Index automatically at startup").changed() {
        let _ = app.service.set_index_on_startup(auto);
    }

    ui.add_space(8.0);
    let busy = app.service.is_indexing() || app.progress_active;
    ui.horizontal(|ui| {
        if crate::theme::add_enabled(ui, !busy, egui::Button::new("Index All")).clicked() {
            app.start_index_job(IndexJob::IndexAll);
        }
        if crate::theme::add_enabled(ui, !busy, egui::Button::new("Rebuild Index")).clicked() {
            app.start_index_job(IndexJob::Rebuild);
        }
        if crate::theme::add_enabled(ui, !busy, egui::Button::new("Clear Index")).clicked() {
            app.start_index_job(IndexJob::Clear);
        }
    });

    ui.add_space(8.0);

    if app.service.is_indexing() || app.progress_active {
        ui.horizontal(|ui| {
            ui.spinner();
            if let Some(progress) = app.service.current_progress() {
                ui.label(format!("Processed: {} files", progress.files_processed));
            } else {
                ui.label("Indexing…");
            }
        });
    }

    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);
    let mut refresh = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Statistics").strong());
        if ui.small_button("Refresh").clicked() {
            refresh = true;
        }
        if refresh {
            app.refresh_statistics();
        }
        if app.statistics_loading {
            ui.spinner();
            ui.weak("Refreshing…");
        }
    });
    ui.add_space(4.0);

    let Some(stats) = &app.statistics else {
        ui.weak("Statistics unavailable.");
        return;
    };

    stat_row(ui, "Indexed documents", stats.indexed_documents);
    stat_row(ui, "Indexed folders", stats.indexed_folders);
    stat_text_row(
        ui,
        "Index size",
        &glintindex_core::format_byte_size(stats.index_size_bytes),
    );
    info_row(
        ui,
        "Index location",
        &app.service.index_path().display().to_string(),
    );

    if let Some(progress) = &app.last_job_progress {
        ui.add_space(8.0);
        ui.label(RichText::new("Last indexing run").strong());
        stat_row(ui, "Files indexed", progress.files_indexed);
        stat_row(ui, "Files re-indexed", progress.files_reindexed);
        stat_row(ui, "Files skipped", progress.files_unchanged);
        if progress.files_removed > 0 {
            stat_row(ui, "Files removed", progress.files_removed);
        }
        if progress.files_failed > 0 {
            stat_row(ui, "Files failed", progress.files_failed);
        }
        if progress.parser_errors > 0 || progress.parser_panics > 0 {
            ui.add_space(4.0);
            ui.label(RichText::new("Parser issues").strong());
            if progress.parser_errors > 0 {
                stat_row(ui, "Parser errors", progress.parser_errors);
            }
            if progress.parser_panics > 0 {
                stat_row(ui, "Parser panics", progress.parser_panics);
            }
        }
    } else if let Some(last) = &stats.last_indexing_result {
        ui.add_space(8.0);
        ui.label(RichText::new("Last indexing run").strong());
        stat_row(ui, "Files indexed", last.files_indexed);
        stat_row(ui, "Files re-indexed", last.files_reindexed);
        stat_row(ui, "Files skipped", last.files_skipped);
        stat_row(ui, "Files failed", last.files_failed);
        if last.parser_errors > 0 || last.parser_panics > 0 {
            ui.add_space(4.0);
            ui.label(RichText::new("Parser issues").strong());
            if last.parser_errors > 0 {
                stat_row(ui, "Parser errors", last.parser_errors);
            }
            if last.parser_panics > 0 {
                stat_row(ui, "Parser panics", last.parser_panics);
            }
        }
    }
}

fn stat_row(ui: &mut egui::Ui, label: &str, value: u64) {
    stat_text_row(ui, label, &value.to_string());
}

fn stat_text_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.weak(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(value);
        });
    });
}

// ── About ──────────────────────────────────────────────────────

fn about_page(ui: &mut egui::Ui) {
    page_header(ui, "About");
    info_row(ui, "Application", APP_NAME);
    info_row(ui, "Version", APP_VERSION);
    info_row(ui, "Description", APP_DESCRIPTION);
    info_row(ui, "Rust Version", RUST_VERSION);
    info_row(ui, "License", APP_LICENSE);
}

/// Opens settings on a specific page (used by the empty state).
pub fn open_at(app: &mut GlintApp, page: SettingsPage) {
    app.view = View::Settings;
    app.settings_page = page;
}
