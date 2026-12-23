//! Slim status bar: application status, cached index summary, pagination,
//! and quick theme/settings controls.

use eframe::egui::{self, Align, Layout, RichText};

use crate::app::{GlintApp, SettingsPage, View};
use crate::theme::{self, Palette};
use crate::ui::components::{self, ButtonKind};

pub fn show(app: &mut GlintApp, ui: &mut egui::Ui) {
    let p = Palette::for_ui(ui);
    egui::Panel::bottom("status_bar")
        .frame(
            egui::Frame::new()
                .fill(p.surface)
                .inner_margin(egui::Margin::symmetric(12, 6)),
        )
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                let status_color = if app.status.to_ascii_lowercase().contains("fail")
                    || app.status.to_ascii_lowercase().contains("error")
                {
                    p.error
                } else {
                    p.text_secondary
                };
                ui.add(
                    egui::Label::new(RichText::new(&app.status).color(status_color))
                        .truncate()
                        .selectable(false),
                );

                ui.add_space(8.0);
                ui.label(RichText::new("•").color(p.border_strong));
                ui.add_space(4.0);
                let (documents, folders) = (
                    app.statistics.as_ref().map(|stats| stats.indexed_documents),
                    app.service.config().indexed_folders.len(),
                );
                let summary = match documents {
                    Some(documents) => format!("{documents} files · {folders} folders"),
                    None => format!("{folders} folders"),
                };
                ui.label(RichText::new(summary).small().color(p.text_muted));

                if app.service.is_indexing() || app.progress_active {
                    ui.add_space(4.0);
                    ui.spinner();
                    ui.label(RichText::new("Indexing…").small().color(p.accent));
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if components::styled_button(ui, "Settings", ButtonKind::Ghost, true).clicked()
                    {
                        app.view = View::Settings;
                        app.settings_page = SettingsPage::General;
                    }

                    let resolved = theme::resolve_theme(ui.ctx(), app.service.config().theme);
                    let next = match resolved {
                        glintindex_core::Theme::Dark => glintindex_core::Theme::Light,
                        _ => glintindex_core::Theme::Dark,
                    };
                    let label = match resolved {
                        glintindex_core::Theme::Dark => "☀ Light",
                        _ => "☾ Dark",
                    };
                    if components::styled_button(ui, label, ButtonKind::Ghost, true)
                        .on_hover_text("Switch theme")
                        .clicked()
                    {
                        let _ = app.service.set_theme(next);
                        app.applied_theme = None;
                    }

                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!("Page {} of {}", app.current_page, app.total_pages))
                            .small()
                            .color(p.text_secondary),
                    );
                    if components::styled_button(
                        ui,
                        "Next",
                        ButtonKind::Ghost,
                        app.current_page < app.total_pages,
                    )
                    .clicked()
                    {
                        app.change_page(1);
                    }
                    if components::styled_button(
                        ui,
                        "Previous",
                        ButtonKind::Ghost,
                        app.current_page > 1,
                    )
                    .clicked()
                    {
                        app.change_page(-1);
                    }
                });
            });
        });
}
