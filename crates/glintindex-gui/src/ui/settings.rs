//! Settings view: themed sidebar, cards, and immediate-save pages.

use std::collections::BTreeSet;
use std::path::PathBuf;

use eframe::egui::{self, Align, Layout, RichText};

use crate::app::{GlintApp, IndexJob, SettingsPage, View};
use crate::search::query_eligible;
use crate::theme::{Palette, metrics};
use crate::ui::components::{self, BadgeKind, ButtonKind};

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const APP_NAME: &str = env!("CARGO_PKG_NAME");
const APP_DESCRIPTION: &str = env!("CARGO_PKG_DESCRIPTION");
const RUST_VERSION: &str = env!("CARGO_PKG_RUST_VERSION");
const APP_LICENSE: &str = env!("CARGO_PKG_LICENSE");

pub(crate) const FONT_SIZE_MIN: i32 = 8;
pub(crate) const FONT_SIZE_MAX: i32 = 32;

/// Draws the settings view.
pub fn show(app: &mut GlintApp, ui: &mut egui::Ui) {
    let p = Palette::for_ui(ui);
    let header = egui::Panel::top("settings_header")
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(p.surface)
                .inner_margin(egui::Margin::symmetric(16, 10)),
        )
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                if components::styled_button(ui, "‹  Back", ButtonKind::Secondary, true).clicked()
                {
                    app.leave_settings();
                }
                ui.add_space(4.0);
                ui.heading("Settings");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    components::badge(ui, "Saved automatically", BadgeKind::Success);
                });
            });
        });
    let header_rect = header.response.rect;
    ui.painter().line_segment(
        [
            egui::pos2(header_rect.left(), header_rect.bottom() - 0.5),
            egui::pos2(header_rect.right(), header_rect.bottom() - 0.5),
        ],
        egui::Stroke::new(metrics::BORDER_WIDTH, p.border),
    );

    let nav = egui::Panel::left("settings_nav")
        .show_separator_line(false)
        .resizable(false)
        .exact_size(nav_panel_width(ui))
        .frame(
            egui::Frame::new()
                .fill(p.surface)
                .inner_margin(egui::Margin::symmetric(0, 8)),
        )
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            for page in SettingsPage::ALL {
                let selected = app.settings_page == page;
                let row = components::list_row(ui, page.label(), selected);
                if row.clicked() || row.changed() {
                    app.settings_page = page;
                    if page == SettingsPage::Index {
                        app.refresh_statistics();
                    }
                    if page != SettingsPage::Appearance {
                        app.commit_font_size();
                    }
                }
            }
        });
    let nav_rect = nav.response.rect;
    ui.painter().line_segment(
        [
            egui::pos2(nav_rect.right() - 0.5, nav_rect.top()),
            egui::pos2(nav_rect.right() - 0.5, nav_rect.bottom()),
        ],
        egui::Stroke::new(metrics::BORDER_WIDTH, p.border),
    );

    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(p.app_bg)
                .inner_margin(egui::Margin::symmetric(24, 0)),
        )
        .show(ui, |ui| {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                app.discard_font_size();
                app.leave_settings();
                return;
            }
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let width = ui.available_width().min(760.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(width, 0.0),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.set_max_width(width);
                            match app.settings_page {
                                SettingsPage::General => general_page(app, ui),
                                SettingsPage::Appearance => appearance_page(app, ui),
                                SettingsPage::IndexedFolders => indexed_folders_page(app, ui),
                                SettingsPage::IgnoredFolders => ignored_folders_page(app, ui),
                                SettingsPage::FileFormats => file_formats_page(app, ui),
                                SettingsPage::Index => index_page(app, ui),
                                SettingsPage::About => about_page(ui),
                            }
                        },
                    );
                });
        });
}

fn page_header(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.add_space(8.0);
    ui.heading(title);
    components::helper_text(ui, subtitle);
    ui.add_space(8.0);
}

fn card_show(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let width = ui.available_width();
    let p = Palette::for_ui(ui);
    let section = components::card(ui).show(ui, |ui| {
        ui.set_min_width((width - 32.0).max(160.0));
        add(ui);
    });
    let rect = section.response.rect;
    ui.painter().line_segment(
        [
            egui::pos2(rect.left(), rect.bottom() - 0.5),
            egui::pos2(rect.right(), rect.bottom() - 0.5),
        ],
        egui::Stroke::new(metrics::BORDER_WIDTH, p.border),
    );
}

fn nav_panel_width(ui: &egui::Ui) -> f32 {
    let style = ui.style();
    let font_id = style
        .text_styles
        .get(&egui::TextStyle::Body)
        .cloned()
        .unwrap_or_else(|| egui::FontId::proportional(14.0));
    let row_padding = style.spacing.button_padding.x * 2.0 + 12.0;
    let widest = SettingsPage::ALL
        .iter()
        .map(|page| measure_label_width(ui, page.label(), &font_id))
        .fold(0.0, f32::max);
    (widest + row_padding + 16.0).clamp(220.0, 420.0)
}

fn measure_label_width(ui: &egui::Ui, text: &str, font_id: &egui::FontId) -> f32 {
    ui.ctx()
        .fonts_mut(|fonts| {
            fonts.layout_no_wrap(text.to_owned(), font_id.clone(), egui::Color32::WHITE)
        })
        .size()
        .x
}

fn info_row(ui: &mut egui::Ui, label: &str, value: &str) {
    let p = Palette::for_ui(ui);
    ui.label(RichText::new(label).small().color(p.text_muted));
    ui.add(
        egui::Label::new(RichText::new(value).monospace().color(p.text_primary))
            .selectable(true)
            .wrap(),
    );
    ui.add_space(7.0);
}

fn toggle_switch(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let p = Palette::for_ui(ui);
    let size = egui::vec2(42.0, 24.0);
    let (rect, mut response) = ui.allocate_exact_size(size, egui::Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, ""));
    let rounding = rect.height() / 2.0;
    let track = if *on { p.accent } else { p.border_strong };
    ui.painter().rect_filled(rect, rounding, track);
    let travel = rect.width() - rect.height();
    let t = ui.ctx().animate_bool(response.id, *on);
    let cx = rect.left() + 2.0 + (rect.height() - 4.0) / 2.0 + t * travel.max(0.0);
    ui.painter().circle_filled(
        egui::pos2(cx, rect.center().y),
        (rect.height() - 4.0) / 2.0,
        if *on { p.on_accent } else { p.surface },
    );
    components::focus_ring(ui, &response);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn card_error(ui: &mut egui::Ui, error: &str) {
    let p = Palette::for_ui(ui);
    egui::Frame::new()
        .fill(p.destructive_hover_bg)
        .stroke(egui::Stroke::new(1.0, p.destructive_border))
        .corner_radius(egui::CornerRadius::ZERO)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.colored_label(p.error, error);
        });
}

// ── General ────────────────────────────────────────────────────

fn general_page(app: &mut GlintApp, ui: &mut egui::Ui) {
    page_header(
        ui,
        "General",
        "Application information and search behavior.",
    );
    card_show(ui, |ui| {
        components::section_title(ui, "Application", None);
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
    });

    card_show(ui, |ui| {
        components::section_title(ui, "Search", None);
        let p = Palette::for_ui(ui);
        let before = app.service.config().fuzzy_search;
        let mut fuzzy = before;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Fuzzy search (typo tolerance)").color(p.text_primary));
                components::helper_text(ui, "Tolerates single-character typos in search terms.");
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                toggle_switch(ui, &mut fuzzy);
            });
        });
        if fuzzy != before {
            let _ = app.service.set_fuzzy_search(fuzzy);
            if query_eligible(&app.query) {
                app.dispatch_search();
            }
        }
    });
}

// ── Appearance ─────────────────────────────────────────────────

fn appearance_page(app: &mut GlintApp, ui: &mut egui::Ui) {
    page_header(ui, "Appearance", "Choose a theme and reading size.");
    card_show(ui, |ui| {
        components::section_title(
            ui,
            "Theme",
            Some("System follows your operating system preference."),
        );
        let current = app.service.config().theme;
        ui.horizontal_wrapped(|ui| {
            for (theme, label) in [
                (glintindex_core::Theme::System, "System"),
                (glintindex_core::Theme::Light, "☀ Light"),
                (glintindex_core::Theme::Dark, "☾ Dark"),
            ] {
                let kind = if current == theme {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Secondary
                };
                if components::styled_button(ui, label, kind, true).clicked() {
                    let _ = app.service.set_theme(theme);
                    app.applied_theme = None;
                }
            }
        });
    });

    card_show(ui, |ui| {
        components::section_title(
            ui,
            "Font Size",
            Some("Applies after releasing the slider or pressing Enter."),
        );
        let current = app.service.config().clamped_font_size() as i32;
        let mut size = app.font_size_draft.unwrap_or(current);
        let slider = ui.add(
            egui::Slider::new(&mut size, FONT_SIZE_MIN..=FONT_SIZE_MAX)
                .text("Application font size (8–32)"),
        );
        components::focus_ring(ui, &slider);
        if slider.changed() {
            app.stage_font_size(size);
        }
        let escaped = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let dropped = (slider.drag_stopped() || slider.lost_focus()) && !escaped;
        let abandoned = app.font_size_draft.is_some()
            && !slider.has_focus()
            && !slider.dragged()
            && !slider.changed();
        if dropped || abandoned {
            app.commit_font_size();
        }
    });
}

// ── Indexed Folders ────────────────────────────────────────────

fn indexed_folders_page(app: &mut GlintApp, ui: &mut egui::Ui) {
    page_header(
        ui,
        "Indexed Folders",
        "Folders scanned for files. Paths are matched case-sensitively by your operating system.",
    );
    if components::styled_button(ui, "＋  Add Folder…", ButtonKind::Primary, true).clicked()
        && let Some(path) = rfd::FileDialog::new()
            .set_title("Select Folder to Index")
            .pick_folder()
        && let Err(e) = app.service.add_folder(&path)
    {
        tracing::warn!(target: "glintindex::gui", path = %path.display(), error = %e, "add folder failed");
    }
    ui.add_space(10.0);

    let folders: Vec<(PathBuf, bool)> = app
        .service
        .indexed_folders()
        .iter()
        .map(|f| (f.path.clone(), f.enabled))
        .collect();
    if folders.is_empty() {
        card_show(ui, |ui| {
            components::empty_state(
                ui,
                "＋",
                "No folders configured",
                "Add a folder to start building your search index.",
            );
        });
        return;
    }
    for (path, enabled) in folders {
        card_show(ui, |ui| {
            let p = Palette::for_ui(ui);
            ui.horizontal(|ui| {
                components::badge(
                    ui,
                    if enabled { "Enabled" } else { "Disabled" },
                    if enabled {
                        BadgeKind::Success
                    } else {
                        BadgeKind::Neutral
                    },
                );
                let path_width = (ui.available_width() - 170.0).max(80.0);
                ui.add_sized(
                    [path_width, 22.0],
                    egui::Label::new(
                        RichText::new(path.display().to_string())
                            .monospace()
                            .color(p.text_primary),
                    )
                    .truncate()
                    .selectable(true),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if components::styled_button(ui, "Remove", ButtonKind::Destructive, true)
                        .clicked()
                    {
                        let _ = app.service.remove_folder(&path);
                    }
                    let toggle = if enabled { "Disable" } else { "Enable" };
                    if components::styled_button(ui, toggle, ButtonKind::Secondary, true).clicked()
                    {
                        let _ = if enabled {
                            app.service.disable_folder(&path)
                        } else {
                            app.service.enable_folder(&path)
                        };
                    }
                });
            });
        });
    }
}

// ── Ignored Patterns ───────────────────────────────────────────

fn ignored_folders_page(app: &mut GlintApp, ui: &mut egui::Ui) {
    page_header(
        ui,
        "Ignored Patterns",
        "Exclude files or directories by name at any depth using exact names or wildcards such as .*, *.tmp, or .*/ for directories only.",
    );
    card_show(ui, |ui| {
        let p = Palette::for_ui(ui);
        let mut submit = false;
        ui.horizontal(|ui| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut app.ignored_pattern_draft)
                    .hint_text("Name or pattern, e.g. .*")
                    .desired_width((ui.available_width() - 90.0).max(180.0)),
            );
            components::focus_ring(ui, &response);
            submit |= response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            submit |= components::styled_button(ui, "Add", ButtonKind::Primary, true).clicked();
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
            card_error(ui, error);
        }
        ui.add_space(10.0);
        let names: Vec<String> = app.service.ignored_folders().to_vec();
        if names.is_empty() {
            ui.label(RichText::new("No ignore patterns configured.").color(p.text_muted));
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for name in names {
                egui::Frame::new()
                    .fill(p.control_bg)
                    .stroke(egui::Stroke::new(1.0, p.border))
                    .corner_radius(egui::CornerRadius::same(metrics::RADIUS_SHARP))
                    .inner_margin(egui::Margin::symmetric(10, 4))
                    .show(ui, |ui| {
                        ui.horizontal_centered(|ui| {
                            ui.label(RichText::new(&name).monospace().color(p.text_primary))
                                .on_hover_text(&name);
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("×").color(p.text_secondary))
                                        .frame(false),
                                )
                                .on_hover_text(format!("Remove pattern {name}"))
                                .clicked()
                            {
                                match app.service.remove_ignored_folder(&name) {
                                    Ok(()) => app.ignored_pattern_error = None,
                                    Err(err) => app.ignored_pattern_error = Some(err.to_string()),
                                }
                            }
                        });
                    });
            }
        });
    });
}

// ── File Formats & Image Metadata ──────────────────────────────

fn category_for(ext: &str) -> &'static str {
    const SHELL: &[&str] = &[
        "sh", "bash", "zsh", "fish", "ps1", "bat", "cmd", "psm1", "psd1",
    ];
    const DOCS: &[&str] = &[
        "txt", "md", "log", "pdf", "doc", "docx", "docm", "xlsx", "xlsm", "xlsb", "xls", "pptx",
        "pptm", "rtf", "odt",
    ];
    const CONFIG: &[&str] = &[
        "json",
        "yaml",
        "yml",
        "toml",
        "xml",
        "csv",
        "ini",
        "cfg",
        "conf",
        "env",
        "gitignore",
        "dockerignore",
        "editorconfig",
        "makefile",
        "cmake",
        "gradle",
        "sbt",
        "cabal",
        "gemspec",
        "podspec",
        "csproj",
        "vbproj",
        "fsproj",
        "vcxproj",
        "sln",
    ];
    const CODE: &[&str] = &[
        "rs", "c", "cpp", "h", "hpp", "py", "go", "java", "kt", "js", "jsx", "ts", "tsx", "html",
        "css", "scss", "sql", "rb", "php", "pl", "pm", "r", "scala", "swift", "m", "mm", "cs",
        "fs", "fsx", "vb", "lua", "ex", "exs", "erl", "hs", "lhs", "clj", "cljs", "ml", "mli",
        "zig", "nim", "cr", "d",
    ];
    if SHELL.contains(&ext) {
        "Shell & Scripts"
    } else if DOCS.contains(&ext) {
        "Documents & Spreadsheets"
    } else if CONFIG.contains(&ext) {
        "Config & Data"
    } else if CODE.contains(&ext) {
        "Code"
    } else {
        "Other"
    }
}

fn file_formats_page(app: &mut GlintApp, ui: &mut egui::Ui) {
    page_header(
        ui,
        "File Formats",
        "Choose which formats have searchable contents extracted. Every non-ignored file remains searchable by filename and path.",
    );
    card_show(ui, |ui| {
        let p = Palette::for_ui(ui);
        let enabled: BTreeSet<String> = app.service.indexed_extensions().iter().cloned().collect();
        let supported = app.service.supported_extensions();
        let binding_supported = supported.iter().cloned().collect::<BTreeSet<_>>();
        let selected_builtin = supported
            .iter()
            .filter(|ext| enabled.contains(*ext))
            .count();
        ui.horizontal_wrapped(|ui| {
            components::section_title(ui, "Built-in content formats", None);
            components::badge(
                ui,
                &format!("{selected_builtin} of {} selected", supported.len()),
                BadgeKind::Accent,
            );
        });
        components::helper_text(
            ui,
            "Groups combine related file types. Changes apply on the next indexing run.",
        );
        ui.add_space(8.0);

        ui.horizontal_wrapped(|ui| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut app.format_filter_draft)
                    .hint_text("Filter formats…")
                    .desired_width((ui.available_width() - 310.0).max(160.0)),
            );
            components::focus_ring(ui, &response);
            let filter = app.format_filter_draft.trim().to_ascii_lowercase();
            let custom: Vec<String> = enabled
                .iter()
                .filter(|ext| !binding_supported.contains(*ext))
                .cloned()
                .collect();
            if components::styled_button(ui, "Select all", ButtonKind::Secondary, true).clicked() {
                let mut all: BTreeSet<String> = supported.iter().cloned().collect();
                all.extend(custom.iter().cloned());
                match app
                    .service
                    .set_indexed_extensions(&all.into_iter().collect::<Vec<_>>())
                {
                    Ok(()) => app.format_error = None,
                    Err(err) => app.format_error = Some(err.to_string()),
                }
            }
            if components::styled_button(ui, "Clear", ButtonKind::Secondary, true)
                .on_hover_text("Disable built-in content formats; custom formats remain")
                .clicked()
            {
                let mut next: BTreeSet<String> = custom.into_iter().collect();
                for ext in &supported {
                    if filter.is_empty() || ext.to_ascii_lowercase().contains(&filter) {
                        next.remove(ext);
                    }
                }
                match app
                    .service
                    .set_indexed_extensions(&next.into_iter().collect::<Vec<_>>())
                {
                    Ok(()) => app.format_error = None,
                    Err(err) => app.format_error = Some(err.to_string()),
                }
            }
            if components::styled_button(ui, "Reset defaults", ButtonKind::Secondary, true)
                .clicked()
            {
                match app.service.reset_indexed_extensions() {
                    Ok(()) => app.format_error = None,
                    Err(err) => app.format_error = Some(err.to_string()),
                }
            }
        });
        if let Some(error) = &app.format_error {
            card_error(ui, error);
        }
        ui.add_space(6.0);

        let filter = app.format_filter_draft.trim().to_ascii_lowercase();
        let mut toggle: Option<(String, bool)> = None;
        for category in [
            "Code",
            "Config & Data",
            "Documents & Spreadsheets",
            "Shell & Scripts",
            "Other",
        ] {
            let exts: Vec<&String> = supported
                .iter()
                .filter(|ext| {
                    category_for(ext) == category
                        && (filter.is_empty() || ext.to_ascii_lowercase().contains(&filter))
                })
                .collect();
            if exts.is_empty() {
                continue;
            }
            let selected = exts.iter().filter(|ext| enabled.contains(**ext)).count();
            egui::CollapsingHeader::new(format!("{category}  ({selected}/{})", exts.len()))
                .id_salt(format!("format_group_{category}"))
                .open(if filter.is_empty() { None } else { Some(true) })
                .default_open(category == "Code")
                .show(ui, |ui| {
                    egui::Grid::new(format!("format_grid_{category}"))
                        .num_columns(3)
                        .spacing([18.0, 6.0])
                        .show(ui, |ui| {
                            for (index, ext) in exts.iter().enumerate() {
                                let mut on = enabled.contains(*ext);
                                let response = ui.checkbox(&mut on, *ext);
                                components::focus_ring(ui, &response);
                                if response.changed() {
                                    toggle = Some(((*ext).clone(), on));
                                }
                                if (index + 1) % 3 == 0 {
                                    ui.end_row();
                                }
                            }
                        });
                });
        }
        if let Some((ext, enable)) = toggle {
            let result = if enable {
                app.service.add_indexed_extension(&ext)
            } else {
                app.service.remove_indexed_extension(&ext)
            };
            app.format_error = result.err().map(|err| err.to_string());
        }
        ui.add_space(10.0);
        ui.label(
            RichText::new("Custom plain-text extensions")
                .strong()
                .color(p.text_primary),
        );
        let custom: Vec<String> = enabled
            .iter()
            .filter(|ext| !binding_supported.contains(*ext))
            .cloned()
            .collect();
        if custom.is_empty() {
            ui.label(RichText::new("No custom extensions. Add one below.").color(p.text_muted));
        } else {
            ui.horizontal_wrapped(|ui| {
                for ext in custom {
                    if components::styled_button(
                        ui,
                        &format!("{ext}  ×"),
                        ButtonKind::Secondary,
                        true,
                    )
                    .on_hover_text(format!("Remove custom format {ext}"))
                    .clicked()
                    {
                        match app.service.remove_indexed_extension(&ext) {
                            Ok(()) => app.format_error = None,
                            Err(err) => app.format_error = Some(err.to_string()),
                        }
                    }
                }
            });
        }
        ui.add_space(6.0);
        let mut submit = false;
        ui.horizontal(|ui| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut app.format_extension_draft)
                    .hint_text("Custom extension, e.g. tex")
                    .desired_width((ui.available_width() - 90.0).max(180.0)),
            );
            components::focus_ring(ui, &response);
            submit |= response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            submit |= components::styled_button(ui, "Add", ButtonKind::Secondary, true).clicked();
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
        let _ = p;
    });

    card_show(ui, |ui| {
        let p = Palette::for_ui(ui);
        components::section_title(ui, "Image metadata (EXIF)", None);
        components::helper_text(
            ui,
            "Optional extra searchable text for images. Dimensions, camera make/model, capture date, description, and software only. GPS coordinates and personal identifiers are never extracted.",
        );
        ui.add_space(8.0);
        let available = glintindex_core::image_metadata_available();
        let mut extract = app.service.extract_image_metadata();
        let response = ui.add_enabled(
            available,
            egui::Checkbox::new(&mut extract, "Extract EXIF metadata from images"),
        );
        components::focus_ring(ui, &response);
        if response.changed() {
            match app.service.set_extract_image_metadata(extract) {
                Ok(()) => app.format_error = None,
                Err(err) => app.format_error = Some(err.to_string()),
            }
        }
        if !available {
            ui.label(
                RichText::new("Image metadata extraction is not available in this build.")
                    .color(p.warning),
            );
        }
        let can_index = app.service.has_enabled_folders() && !app.service.is_indexing();
        if components::styled_button(ui, "↻  Re-index now", ButtonKind::Secondary, can_index)
            .on_disabled_hover_text("Add an indexed folder or wait for the current job to finish")
            .clicked()
        {
            app.start_index_job(IndexJob::IndexAll);
        }
    });
}

// ── Index ──────────────────────────────────────────────────────

fn index_page(app: &mut GlintApp, ui: &mut egui::Ui) {
    page_header(
        ui,
        "Index",
        "Manage indexing jobs and inspect the current index.",
    );
    card_show(ui, |ui| {
        let p = Palette::for_ui(ui);
        let mut auto = app.service.config().index_on_startup;
        let checkbox = ui.checkbox(&mut auto, "Index automatically at startup");
        components::focus_ring(ui, &checkbox);
        if checkbox.changed() {
            let _ = app.service.set_index_on_startup(auto);
        }
        ui.add_space(10.0);
        let busy = app.service.is_indexing() || app.progress_active;
        ui.horizontal_wrapped(|ui| {
            if components::styled_button(ui, "Index All", ButtonKind::Primary, !busy).clicked() {
                app.start_index_job(IndexJob::IndexAll);
            }
            if components::styled_button(ui, "Rebuild Index", ButtonKind::Secondary, !busy)
                .clicked()
            {
                app.start_index_job(IndexJob::Rebuild);
            }
            if components::styled_button(ui, "Clear Index", ButtonKind::Destructive, !busy)
                .clicked()
            {
                app.start_index_job(IndexJob::Clear);
            }
        });
        ui.add_space(10.0);
        if app.service.is_indexing() || app.progress_active {
            ui.horizontal(|ui| {
                ui.spinner();
                let text = app
                    .service
                    .current_progress()
                    .map(|progress| format!("Processed: {} files", progress.files_processed))
                    .unwrap_or_else(|| "Indexing…".to_string());
                ui.label(RichText::new(text).color(p.accent));
            });
        }
    });

    card_show(ui, |ui| {
        let p = Palette::for_ui(ui);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Statistics").strong().color(p.text_primary));
            if components::styled_button(ui, "Refresh", ButtonKind::Ghost, true).clicked() {
                app.refresh_statistics();
            }
            if app.statistics_loading {
                ui.spinner();
                ui.label(RichText::new("Refreshing…").small().color(p.text_secondary));
            }
        });
        ui.add_space(4.0);
        let Some(stats) = &app.statistics else {
            ui.label(RichText::new("Statistics unavailable.").color(p.text_muted));
            return;
        };
        stat_row(
            ui,
            "Indexed documents",
            &stats.indexed_documents.to_string(),
        );
        stat_row(ui, "Indexed folders", &stats.indexed_folders.to_string());
        stat_row(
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
            ui.add_space(6.0);
            ui.label(
                RichText::new("Last indexing run")
                    .strong()
                    .color(p.text_primary),
            );
            stat_row(ui, "Files indexed", &progress.files_indexed.to_string());
            stat_row(
                ui,
                "Files re-indexed",
                &progress.files_reindexed.to_string(),
            );
            stat_row(ui, "Files skipped", &progress.files_unchanged.to_string());
            if progress.files_removed > 0 {
                stat_row(ui, "Files removed", &progress.files_removed.to_string());
            }
            if progress.files_failed > 0 {
                stat_row(ui, "Files failed", &progress.files_failed.to_string());
            }
            if progress.parser_errors > 0 {
                stat_row(ui, "Parser errors", &progress.parser_errors.to_string());
            }
            if progress.parser_panics > 0 {
                stat_row(ui, "Parser panics", &progress.parser_panics.to_string());
            }
        } else if let Some(last) = &stats.last_indexing_result {
            ui.add_space(6.0);
            ui.label(
                RichText::new("Last indexing run")
                    .strong()
                    .color(p.text_primary),
            );
            stat_row(ui, "Files indexed", &last.files_indexed.to_string());
            stat_row(ui, "Files re-indexed", &last.files_reindexed.to_string());
            stat_row(ui, "Files skipped", &last.files_skipped.to_string());
            stat_row(ui, "Files failed", &last.files_failed.to_string());
        }
    });
}

fn stat_row(ui: &mut egui::Ui, label: &str, value: &str) {
    let p = Palette::for_ui(ui);
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(p.text_secondary));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(value).monospace().color(p.text_primary));
        });
    });
}

// ── About ──────────────────────────────────────────────────────

fn about_page(ui: &mut egui::Ui) {
    page_header(ui, "About", "GlintIndex local desktop search.");
    card_show(ui, |ui| {
        info_row(ui, "Application", APP_NAME);
        info_row(ui, "Version", APP_VERSION);
        ui.label(
            RichText::new("Description")
                .small()
                .color(Palette::for_ui(ui).text_muted),
        );
        components::helper_text(ui, APP_DESCRIPTION);
        ui.add_space(8.0);
        info_row(ui, "Rust Version", RUST_VERSION);
        info_row(ui, "License", APP_LICENSE);
    });
}

/// Opens settings on a specific page (used by the empty state).
pub fn open_at(app: &mut GlintApp, page: SettingsPage) {
    app.view = View::Settings;
    app.settings_page = page;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_format_categories_cover_every_supported_extension() {
        let groups = [
            "Code",
            "Config & Data",
            "Documents & Spreadsheets",
            "Shell & Scripts",
            "Other",
        ];
        for extension in glintindex_core::builtin_extensions() {
            assert!(
                groups.contains(&category_for(&extension)),
                "extension {extension} is not in a known category"
            );
        }
    }
}
