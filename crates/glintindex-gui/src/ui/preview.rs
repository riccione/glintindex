//! Preview pane.
//!
//! Central panel with action buttons (Open / Open Folder / Copy Path)
//! above a scrollable monospace preview. The preview renders the
//! toolkit-agnostic [`crate::preview_model`] as an egui `LayoutJob`:
//! dim gray italics for `//` headers and `…` gaps, warm-yellow
//! background for search matches.

use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{
    self, Color32, FontId,
    text::{LayoutJob, TextFormat},
};

use crate::app::GlintApp;
use crate::preview_model::{LineStyle, PreviewModel};
use crate::theme::{Palette, metrics};
use crate::ui::components::{self, ButtonKind};

/// Placeholder shown when nothing is selected.
pub const PLACEHOLDER_TEXT: &str = "Select a file to preview";
/// Placeholder shown while a background preview generation is running.
pub const LOADING_TEXT: &str = "Loading preview…";

/// Cached layout job for one preview model, theme, and font size.
pub struct PreviewLayoutCache {
    model_version: u64,
    font_size: u32,
    text_color: Color32,
    weak_text_color: Color32,
    match_bg: Color32,
    match_fg: Color32,
    pub job: Arc<LayoutJob>,
}

impl PreviewLayoutCache {
    fn new(model_version: u64, font_size: u32, visuals: &egui::Visuals, job: LayoutJob) -> Self {
        let palette = Palette::for_visuals(visuals);
        Self {
            model_version,
            font_size,
            text_color: visuals.text_color(),
            weak_text_color: visuals.weak_text_color(),
            match_bg: palette.match_bg,
            match_fg: palette.match_fg,
            job: Arc::new(job),
        }
    }

    fn matches(&self, model_version: u64, font_size: u32, visuals: &egui::Visuals) -> bool {
        let palette = Palette::for_visuals(visuals);
        self.model_version == model_version
            && self.font_size == font_size
            && self.text_color == visuals.text_color()
            && self.weak_text_color == visuals.weak_text_color()
            && self.match_bg == palette.match_bg
            && self.match_fg == palette.match_fg
    }
}

/// Draws the right preview pane: flush top action toolbar and flat body.
pub fn show(app: &mut GlintApp, ui: &mut egui::Ui) {
    let p = Palette::for_ui(ui);
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(p.app_bg).inner_margin(egui::Margin::ZERO))
        .show(ui, |ui| {
            let selected_path = app.selected_path.clone();
            let file_exists = selected_path.as_ref().is_some_and(|path| path.exists());
            let pane_width = ui.available_width();

            let toolbar = egui::Frame::new()
                .fill(p.surface)
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_min_width((pane_width - 24.0).max(120.0));
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if components::styled_button(
                            ui,
                            "↗  Open",
                            ButtonKind::Secondary,
                            file_exists,
                        )
                        .on_disabled_hover_text(if selected_path.is_some() {
                            "The selected path no longer exists"
                        } else {
                            "Select a file first"
                        })
                        .clicked()
                            && let Some(path) = &selected_path
                            && let Err(e) = crate::file_actions::open_file(path)
                        {
                            tracing::warn!(target: "glintindex::gui", path = %path.display(), error = %e, "open file failed");
                        }

                        if components::styled_button(
                            ui,
                            "▸  Open Folder",
                            ButtonKind::Secondary,
                            selected_path.is_some(),
                        )
                        .on_disabled_hover_text("Select a file first")
                        .clicked()
                            && let Some(path) = &selected_path
                            && let Err(e) = crate::file_actions::reveal_in_file_manager(path)
                        {
                            tracing::warn!(target: "glintindex::gui", path = %path.display(), error = %e, "reveal in file manager failed");
                        }

                        if components::styled_button(
                            ui,
                            "⧉  Copy Path",
                            ButtonKind::Secondary,
                            selected_path.is_some(),
                        )
                        .on_disabled_hover_text("Select a file first")
                        .clicked()
                            && let Some(path) = &selected_path
                        {
                            ui.ctx().copy_text(path.display().to_string());
                        }

                        if let Some(path) = &selected_path {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(path.display().to_string())
                                                .small()
                                                .monospace()
                                                .color(p.text_muted),
                                        )
                                        .truncate(),
                                    );
                                },
                            );
                        }
                    });
                });
            let toolbar_rect = toolbar.response.rect;
            ui.painter().line_segment(
                [
                    egui::pos2(toolbar_rect.left(), toolbar_rect.bottom() - 0.5),
                    egui::pos2(toolbar_rect.right(), toolbar_rect.bottom() - 0.5),
                ],
                egui::Stroke::new(metrics::BORDER_WIDTH, p.border),
            );

            let body_height = ui.available_height().max(120.0);
            egui::Frame::new()
                .fill(p.app_bg)
                .inner_margin(egui::Margin::same(14))
                .show(ui, |ui| {
                    ui.set_min_height((body_height - 28.0).max(80.0));
                    let font_size = app.service.config().clamped_font_size();
                    egui::ScrollArea::vertical()
                        .id_salt("preview_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| match &app.preview_model {
                            Some(_) => {
                                let visuals = ui.visuals();
                                let cache_valid =
                                    app.preview_layout.as_ref().is_some_and(|cache| {
                                        cache.matches(
                                            app.preview_model_version,
                                            font_size,
                                            visuals,
                                        )
                                    });
                                if !cache_valid {
                                    let model =
                                        app.preview_model.as_ref().expect("matched Some above");
                                    let job = to_layout_job(
                                        model,
                                        font_size as f32,
                                        visuals.clone(),
                                    );
                                    app.preview_layout = Some(PreviewLayoutCache::new(
                                        app.preview_model_version,
                                        font_size,
                                        visuals,
                                        job,
                                    ));
                                }
                                let job = Arc::clone(
                                    &app.preview_layout
                                        .as_ref()
                                        .expect("layout cache populated above")
                                        .job,
                                );
                                ui.add(egui::Label::new(job).selectable(true));
                            }
                            None => {
                                let (glyph, title, body) = if app.preview_loading {
                                    (
                                        "◌",
                                        LOADING_TEXT,
                                        "Preparing a focused context preview.",
                                    )
                                } else {
                                    (
                                        "▤",
                                        PLACEHOLDER_TEXT,
                                        "Choose a result to inspect its text, path, and search matches.",
                                    )
                                };
                                components::empty_state(ui, glyph, title, body);
                            }
                        });
                });
        });
}

/// Converts a [`PreviewModel`] into a single `LayoutJob`.
///
/// Dim lines (headers, gaps) render gray and italic; content lines
/// render monospace with warm-yellow backgrounds over match ranges
/// (byte offsets clamped to char boundaries).
pub fn to_layout_job(model: &PreviewModel, font_size: f32, visuals: egui::Visuals) -> LayoutJob {
    let mono = FontId::monospace(font_size);
    let palette = Palette::for_visuals(&visuals);
    let normal = TextFormat {
        font_id: mono.clone(),
        color: palette.text_primary,
        ..Default::default()
    };
    let dim = TextFormat {
        font_id: mono.clone(),
        color: palette.text_muted,
        italics: true,
        ..Default::default()
    };
    let matched = TextFormat {
        font_id: mono.clone(),
        color: palette.match_fg,
        background: palette.match_bg,
        ..Default::default()
    };

    let mut job = LayoutJob::default();
    for line in &model.lines {
        match line.style {
            LineStyle::Dim => {
                job.append(&line.number_prefix, 0.0, dim.clone());
                job.append(&line.text, 0.0, dim.clone());
            }
            LineStyle::Normal => {
                job.append(&line.number_prefix, 0.0, normal.clone());
                append_with_matches(&mut job, &line.text, &line.match_ranges, &normal, &matched);
            }
        }
        job.append("\n", 0.0, normal.clone());
    }
    job
}

/// Appends line text with match ranges styled as highlights.
fn append_with_matches(
    job: &mut LayoutJob,
    text: &str,
    ranges: &[Range<usize>],
    normal: &TextFormat,
    matched: &TextFormat,
) {
    let mut last = 0usize;
    for range in ranges {
        let start = clamp_char_boundary(text, range.start).max(last);
        let end = clamp_char_boundary(text, range.end).max(start);
        if start < last {
            continue;
        }
        job.append(&text[last..start], 0.0, normal.clone());
        job.append(&text[start..end], 0.0, matched.clone());
        last = end;
    }
    job.append(&text[last..], 0.0, normal.clone());
}

/// Clamps a byte offset to the nearest valid char boundary at or below it.
fn clamp_char_boundary(text: &str, byte: usize) -> usize {
    let mut b = byte.min(text.len());
    while b > 0 && !text.is_char_boundary(b) {
        b -= 1;
    }
    b
}
