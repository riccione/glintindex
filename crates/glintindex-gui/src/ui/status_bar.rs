//! Flush bottom status bar: application status, cached index summary,
//! pagination, and the global Light/Dark toggle.

use eframe::egui::{self, Align, Layout, RichText};

use crate::app::GlintApp;
use crate::theme::{self, Palette, metrics};
use crate::ui::components::{self, ButtonKind};

fn count_label(count: u64, singular: &str, plural: &str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}

pub fn show(app: &mut GlintApp, ui: &mut egui::Ui) {
    let p = Palette::for_ui(ui);
    let panel = egui::Panel::bottom("status_bar")
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(p.surface)
                .inner_margin(egui::Margin::symmetric(12, 7)),
        )
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                let lower = app.status.to_ascii_lowercase();
                let status_color = if lower.contains("fail") || lower.contains("error") {
                    p.error
                } else {
                    p.text_secondary
                };
                ui.add(
                    egui::Label::new(RichText::new(&app.status).color(status_color))
                        .truncate()
                        .selectable(false),
                );

                ui.label(RichText::new("│").color(p.border_strong));
                let folders = app.service.config().indexed_folders.len();
                let summary = match app.statistics.as_ref().map(|s| s.indexed_documents) {
                    Some(documents) => format!(
                        "{} · {}",
                        count_label(documents, "file", "files"),
                        count_label(folders as u64, "folder", "folders")
                    ),
                    None => count_label(folders as u64, "folder", "folders"),
                };
                ui.label(RichText::new(summary).small().color(p.text_muted));

                if app.service.is_indexing() || app.progress_active {
                    ui.label(RichText::new("│").color(p.border_strong));
                    ui.spinner();
                    ui.label(RichText::new("Indexing…").small().color(p.accent));
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let resolved = theme::resolve_theme(ui.ctx(), app.service.config().theme);
                    let next = match resolved {
                        glintindex_core::Theme::Dark => glintindex_core::Theme::Light,
                        _ => glintindex_core::Theme::Dark,
                    };
                    let label = match resolved {
                        glintindex_core::Theme::Dark => "☀ Light",
                        _ => "☾ Dark",
                    };
                    if components::styled_button(ui, label, ButtonKind::Secondary, true)
                        .on_hover_text("Switch theme")
                        .clicked()
                    {
                        let _ = app.service.set_theme(next);
                        app.applied_theme = None;
                    }

                    ui.label(RichText::new("│").color(p.border_strong));
                    if components::styled_button(
                        ui,
                        "Next",
                        ButtonKind::Secondary,
                        app.current_page < app.total_pages,
                    )
                    .clicked()
                    {
                        app.change_page(1);
                    }
                    ui.label(
                        RichText::new(format!("Page {} of {}", app.current_page, app.total_pages))
                            .small()
                            .color(p.text_secondary),
                    );
                    if components::styled_button(
                        ui,
                        "Previous",
                        ButtonKind::Secondary,
                        app.current_page > 1,
                    )
                    .clicked()
                    {
                        app.change_page(-1);
                    }
                });
            });
        });

    let rect = panel.response.rect;
    ui.painter().line_segment(
        [
            egui::pos2(rect.left(), rect.top() + 0.5),
            egui::pos2(rect.right(), rect.top() + 0.5),
        ],
        egui::Stroke::new(metrics::BORDER_WIDTH, p.border),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_counts_use_singular_and_plural_grammar() {
        assert_eq!(count_label(0, "folder", "folders"), "0 folders");
        assert_eq!(count_label(1, "folder", "folders"), "1 folder");
        assert_eq!(count_label(2, "folder", "folders"), "2 folders");
        assert_eq!(count_label(1, "file", "files"), "1 file");
    }
}
