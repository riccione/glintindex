//! Results list panel with header, selection states, and empty guidance.

use eframe::egui::{self, RichText};

use crate::app::GlintApp;
use crate::theme::{Palette, metrics};
use crate::ui::components;

pub fn show(app: &mut GlintApp, ui: &mut egui::Ui) {
    let saved_width = app.service.config().main_split_width();
    let mut new_selection = None;
    let p = Palette::for_ui(ui);

    let panel = egui::Panel::left("results_panel")
        .resizable(true)
        .default_size(saved_width as f32)
        .size_range(egui::Rangef::new(120.0, 900.0))
        .frame(
            egui::Frame::new()
                .fill(p.surface)
                .stroke(egui::Stroke::new(1.0, p.border))
                .corner_radius(egui::CornerRadius::same(metrics::RADIUS_MD))
                .inner_margin(egui::Margin::same(12)),
        );

    let response = panel.show(ui, |ui| {
        ui.set_min_width(156.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Results").strong().color(p.text_primary));
            if !app.results.is_empty() {
                components::badge(
                    ui,
                    &app.total_results.to_string(),
                    components::BadgeKind::Neutral,
                );
            }
        });
        ui.add_space(6.0);
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 0.0, p.border);
        ui.add_space(6.0);

        if app.results.is_empty() {
            let (title, body) = if app.query.trim().is_empty() {
                (
                    "Search your files",
                    "Type at least 4 characters to search names and indexed contents.",
                )
            } else {
                (
                    "No matches",
                    "Try a different term or broaden your enabled content formats.",
                )
            };
            components::empty_state(ui, "⌕", title, body);
            return;
        }

        egui::ScrollArea::vertical()
            .id_salt("results_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                for (index, result) in app.results.iter().enumerate() {
                    let selected = app.selected_index == Some(index);
                    let row = components::list_row(ui, result.document.filename(), selected);
                    if row.clicked() || row.changed() {
                        new_selection = Some(index);
                    }
                }
            });
    });

    if let Some(index) = new_selection {
        app.select_result(index);
    }
    persist_sidebar_width(app, ui, response.response.rect.width());
}

fn persist_sidebar_width(app: &mut GlintApp, ui: &egui::Ui, width: f32) {
    if width <= 0.0 {
        return;
    }
    let viewport = ui.ctx().viewport_rect().width();
    if viewport <= 0.0 {
        return;
    }
    let viewport_unchanged = app.last_measured_viewport == Some(viewport);
    if viewport_unchanged && app.last_measured_width != Some(width) {
        let _ = app
            .service
            .set_main_split_width(width.round().clamp(120.0, 900.0) as u32);
    }
    app.last_measured_width = Some(width);
    app.last_measured_viewport = Some(viewport);
}
