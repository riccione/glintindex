//! Welcome/empty state shown when no indexed folders are configured.

use eframe::egui::{self, RichText};

use crate::app::{GlintApp, SettingsPage, View};
use crate::theme::{Palette, metrics};
use crate::ui::components::{self, ButtonKind};
use crate::ui::settings;

pub fn show(app: &mut GlintApp, ui: &mut egui::Ui) {
    egui::CentralPanel::default().show(ui, |ui| {
        let p = Palette::for_ui(ui);
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.18).max(24.0));
            let card_width = ui.available_width().min(560.0);
            ui.allocate_ui_with_layout(
                egui::vec2(card_width, 0.0),
                egui::Layout::top_down(egui::Align::Center),
                |ui| {
                    components::card(ui).show(ui, |ui| {
                        ui.set_min_width((card_width - 36.0).max(240.0));
                        ui.add_space(10.0);
                        if app.empty_indexing {
                            ui.label(RichText::new("◌").size(30.0).color(p.accent));
                            ui.label(
                                RichText::new("Creating your search index…")
                                    .heading()
                                    .color(p.text_primary),
                            );
                            components::helper_text(
                                ui,
                                "This may take several minutes. You can keep the window open while GlintIndex works in the background.",
                            );
                            ui.add_space(12.0);
                            ui.horizontal(|ui| {
                                ui.spinner();
                                if let Some(progress) = app.service.current_progress() {
                                    ui.label(
                                        RichText::new(format!(
                                            "Processed: {} files",
                                            progress.files_processed
                                        ))
                                        .color(p.text_secondary),
                                    );
                                }
                            });
                        } else {
                            ui.label(RichText::new("⌕").size(30.0).color(p.accent));
                            ui.label(
                                RichText::new("Welcome to GlintIndex")
                                    .heading()
                                    .color(p.text_primary),
                            );
                            components::helper_text(
                                ui,
                                "Choose a folder to index. Every file becomes searchable by name and path, while enabled formats add searchable contents.",
                            );
                            ui.add_space(14.0);
                            if components::styled_button(
                                ui,
                                "Choose Folder & Index",
                                ButtonKind::Primary,
                                true,
                            )
                            .clicked()
                                && let Some(path) = rfd::FileDialog::new()
                                    .set_title("Select Folder to Index")
                                    .pick_folder()
                            {
                                app.add_folder_and_index(&path);
                            }
                            ui.add_space(6.0);
                            if components::styled_button(
                                ui,
                                "Open Settings",
                                ButtonKind::Secondary,
                                true,
                            )
                            .clicked()
                            {
                                settings::open_at(app, SettingsPage::IndexedFolders);
                            }
                        }

                        if let Some(error) = &app.empty_error {
                            ui.add_space(12.0);
                            egui::Frame::new()
                                .fill(p.destructive_hover_bg)
                                .stroke(egui::Stroke::new(1.0, p.destructive_border))
                                .corner_radius(egui::CornerRadius::same(metrics::RADIUS_SM))
                                .inner_margin(egui::Margin::same(8))
                                .show(ui, |ui| {
                                    ui.colored_label(p.error, error);
                                });
                        }
                        ui.add_space(8.0);
                    });
                },
            );
        });
    });

    if !app.empty_indexing && app.view == View::Empty && app.service.has_enabled_folders() {
        app.view = View::Main;
    }
}
