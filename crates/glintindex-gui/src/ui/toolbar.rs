//! Flush top command bar: Settings and one unified search field.

use eframe::egui::{self, Key};

use crate::app::{GlintApp, SettingsPage, View};
use crate::theme::{Palette, metrics};
use crate::ui::components::{self, ButtonKind};

pub fn show(app: &mut GlintApp, ui: &mut egui::Ui) {
    let p = Palette::for_ui(ui);
    let panel = egui::Panel::top("toolbar")
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(p.surface)
                .inner_margin(egui::Margin::symmetric(12, 10)),
        )
        .show(ui, |ui| {
            let focus_search = ui.input_mut(|input| {
                input.consume_shortcut(&egui::KeyboardShortcut::new(
                    egui::Modifiers::COMMAND,
                    Key::K,
                ))
            });
            ui.set_min_height(metrics::CONTROL_HEIGHT);
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if components::styled_button(ui, "⚙  Settings", ButtonKind::Secondary, true)
                    .clicked()
                {
                    app.view = View::Settings;
                    app.settings_page = SettingsPage::General;
                }

                let search_width = ui.available_width().max(160.0);
                let wrapper = egui::Frame::new()
                    .fill(p.input_well)
                    .stroke(egui::Stroke::new(metrics::BORDER_WIDTH, p.border_strong))
                    .corner_radius(egui::CornerRadius::same(metrics::RADIUS_SHARP));
                let inner = wrapper.show(ui, |ui| {
                    ui.set_width((search_width - 2.0).max(120.0));
                    ui.set_height(metrics::CONTROL_HEIGHT - 2.0);
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(10.0);
                        ui.label(egui::RichText::new("⌕").size(18.0).color(p.text_muted));
                        ui.add_space(4.0);
                        let trailing_width = 42.0;
                        let field_width = (ui.available_width() - trailing_width - 8.0).max(60.0);
                        let response = ui.add(
                            egui::TextEdit::singleline(&mut app.search_text)
                                .frame(egui::Frame::NONE)
                                .hint_text("Search files…")
                                .desired_width(field_width),
                        );
                        if focus_search {
                            response.request_focus();
                        }
                        ui.add_space(2.0);
                        ui.allocate_ui_with_layout(
                            egui::vec2(trailing_width, 28.0),
                            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                            |ui| {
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
                            },
                        );

                        if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            app.on_query_changed();
                            app.dispatch_search();
                        }
                        response
                    })
                    .inner
                });
                let focused = inner.inner.has_focus();
                if focused || inner.response.hovered() {
                    ui.painter().rect_stroke(
                        inner.response.rect,
                        egui::CornerRadius::same(metrics::RADIUS_SHARP),
                        egui::Stroke::new(
                            if focused { 2.0 } else { 1.0 },
                            if focused {
                                p.focus_ring
                            } else {
                                p.border_strong
                            },
                        ),
                        egui::StrokeKind::Inside,
                    );
                }
            });
        });
    let rect = panel.response.rect;
    ui.painter().line_segment(
        [
            egui::pos2(rect.left(), rect.bottom() - 0.5),
            egui::pos2(rect.right(), rect.bottom() - 0.5),
        ],
        egui::Stroke::new(metrics::BORDER_WIDTH, p.border),
    );
    app.on_query_changed();
}
