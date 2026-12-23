//! Top command bar: Settings, themed search field, and shortcuts.

use eframe::egui::{self, Key};

use crate::app::{GlintApp, SettingsPage, View};
use crate::theme::{Palette, metrics};
use crate::ui::components::{self, ButtonKind};

/// Draws the top toolbar panel.
pub fn show(app: &mut GlintApp, ui: &mut egui::Ui) {
    egui::Panel::top("toolbar").show(ui, |ui| {
        let p = Palette::for_ui(ui);
        let focus_search = ui.input_mut(|input| {
            input.consume_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                Key::K,
            ))
        });
        let frame = components::toolbar_frame(ui);
        let response = frame.show(ui, |ui| {
            ui.set_min_height(metrics::TOOLBAR_HEIGHT);
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if components::styled_button(ui, "⚙  Settings", ButtonKind::Secondary, true)
                    .clicked()
                {
                    app.view = View::Settings;
                    app.settings_page = SettingsPage::General;
                }

                ui.add_space(4.0);
                let search_width = ui.available_width().max(160.0);
                let frame = egui::Frame::new()
                    .fill(p.input_well)
                    .stroke(egui::Stroke::new(1.0, p.border_strong))
                    .corner_radius(egui::CornerRadius::same(metrics::RADIUS_MD))
                    .inner_margin(egui::Margin::symmetric(10, 5));
                let inner = frame.show(ui, |ui| {
                    ui.set_width((search_width - 24.0).max(120.0));
                    ui.horizontal_centered(|ui| {
                        ui.label(egui::RichText::new("⌕").size(18.0).color(p.text_muted));
                        let shortcut_width = 48.0;
                        let field_width = (ui.available_width() - shortcut_width - 8.0).max(80.0);
                        let response = ui.add(
                            egui::TextEdit::singleline(&mut app.search_text)
                                .frame(egui::Frame::NONE)
                                .hint_text("Search files…")
                                .desired_width(field_width),
                        );
                        if focus_search {
                            response.request_focus();
                        }
                        components::focus_ring(ui, &response);
                        if !app.search_text.is_empty() {
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("✖").color(p.text_secondary),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text("Clear search")
                                .clicked()
                            {
                                app.clear_search();
                                response.request_focus();
                            }
                        } else {
                            ui.label(
                                egui::RichText::new(if cfg!(target_os = "macos") {
                                    "⌘ K"
                                } else {
                                    "Ctrl K"
                                })
                                .small()
                                .monospace()
                                .color(p.text_muted),
                            );
                        }

                        if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            app.on_query_changed();
                            app.dispatch_search();
                        }
                    });
                });
                if inner.response.hovered() {
                    // Keep the outer well subtly responsive without changing input behavior.
                    ui.painter().rect_stroke(
                        inner.response.rect,
                        egui::CornerRadius::same(metrics::RADIUS_MD),
                        egui::Stroke::new(1.0, p.border),
                        egui::StrokeKind::Inside,
                    );
                }
            });
        });
        let bottom = response.response.rect.bottom();
        ui.painter().line_segment(
            [
                egui::pos2(response.response.rect.left(), bottom),
                egui::pos2(response.response.rect.right(), bottom),
            ],
            egui::Stroke::new(1.0, p.border),
        );
        app.on_query_changed();
    });
}
