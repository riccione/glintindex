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
    self, RichText, TextStyle,
    text::{LayoutJob, TextFormat},
};

use crate::app::GlintApp;
use crate::preview_model::{LineStyle, PreviewModel};
use crate::theme::Palette;

/// Placeholder shown when nothing is selected.
pub const PLACEHOLDER_TEXT: &str = "Select a file to preview";
/// Placeholder shown while a background preview generation is running.
pub const LOADING_TEXT: &str = "Loading preview…";

/// Cached layout job for one preview model, theme, and font size.
pub struct PreviewLayoutCache {
    model_version: u64,
    font_size: u32,
    palette: Palette,
    pub job: Arc<LayoutJob>,
}

impl PreviewLayoutCache {
    fn new(model_version: u64, font_size: u32, palette: Palette, job: LayoutJob) -> Self {
        Self {
            model_version,
            font_size,
            palette,
            job: Arc::new(job),
        }
    }

    fn matches(&self, model_version: u64, font_size: u32, palette: Palette) -> bool {
        self.model_version == model_version
            && self.font_size == font_size
            && self.palette == palette
    }
}

/// Draws the preview panel (action bar + scrollable preview).
pub fn show(app: &mut GlintApp, ui: &mut egui::Ui) {
    let palette = Palette::of(ui);
    let frame = egui::Frame::central_panel(ui.style()).fill(palette.app_bg);
    egui::CentralPanel::default().frame(frame).show(ui, |ui| {
        let selected_path = app.selected_path.clone();
        let file_exists = selected_path.as_ref().is_some_and(|p| p.exists());

        ui.horizontal(|ui| {
            let open = crate::theme::add_enabled(ui, file_exists, egui::Button::new("Open"));
            if open.clicked()
                && let Some(path) = &selected_path
                && let Err(e) = crate::file_actions::open_file(path)
            {
                tracing::warn!(
                    target: "glintindex::gui",
                    path = %path.display(),
                    error = %e,
                    "open file failed"
                );
            }

            let reveal = crate::theme::add_enabled(
                ui,
                selected_path.is_some(),
                egui::Button::new("Open Folder"),
            );
            if reveal.clicked()
                && let Some(path) = &selected_path
                && let Err(e) = crate::file_actions::reveal_in_file_manager(path)
            {
                tracing::warn!(
                    target: "glintindex::gui",
                    path = %path.display(),
                    error = %e,
                    "reveal in file manager failed"
                );
            }

            let copy = crate::theme::add_enabled(
                ui,
                selected_path.is_some(),
                egui::Button::new("Copy Path"),
            );
            if copy.clicked()
                && let Some(path) = &selected_path
            {
                ui.ctx().copy_text(path.display().to_string());
            }
        });

        ui.separator();

        if let Some(image) = app.preview_image.clone() {
            show_image_preview(app, ui, &image, palette);
            return;
        }

        let font_size = app.service.config().clamped_font_size();
        egui::ScrollArea::vertical()
            .id_salt("preview_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| match &app.preview_model {
                Some(_) => {
                    let cache_valid = app.preview_layout.as_ref().is_some_and(|cache| {
                        cache.matches(app.preview_model_version, font_size, palette)
                    });
                    if !cache_valid {
                        let model = app.preview_model.as_ref().expect("matched Some above");
                        let job = to_layout_job(model, font_size as f32, palette);
                        app.preview_layout = Some(PreviewLayoutCache::new(
                            app.preview_model_version,
                            font_size,
                            palette,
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
                    ui.centered_and_justified(|ui| {
                        if app.preview_loading {
                            ui.weak(LOADING_TEXT);
                        } else {
                            ui.weak(PLACEHOLDER_TEXT);
                        }
                    });
                }
            });
    });
}

/// Draws the decoded image and its quiet metadata caption in the
/// available preview area.
fn show_image_preview(
    app: &mut GlintApp,
    ui: &mut egui::Ui,
    image: &glintindex_core::ImagePreview,
    palette: Palette,
) {
    if app.preview_texture.is_none() {
        let color_image = egui::ColorImage::from_rgba_unmultiplied(
            [image.width as usize, image.height as usize],
            &image.rgba,
        );
        app.preview_texture = Some(ui.ctx().load_texture(
            "preview-image",
            color_image,
            egui::TextureOptions::LINEAR,
        ));
    }
    let Some(texture) = app.preview_texture.as_ref() else {
        return;
    };

    let mut caption = format!(
        "{} · {} × {} · {}",
        image.format,
        image.width,
        image.height,
        glintindex_core::format_byte_size(image.file_size),
    );
    if image.downscaled {
        caption.push_str(&format!(
            " · scaled from {} × {}",
            image.original_width, image.original_height
        ));
    }

    let caption_height = ui.text_style_height(&TextStyle::Small);
    let available = egui::vec2(
        (ui.available_width() - 16.0).max(1.0),
        (ui.available_height() - caption_height - 24.0).max(1.0),
    );
    let image_size = fit_image_size(image.width, image.height, available);

    ui.vertical_centered(|ui| {
        ui.add_space(12.0);
        let response = ui.add(
            egui::Image::new((texture.id(), image_size))
                .corner_radius(2.0)
                .bg_fill(palette.input_bg),
        );
        ui.painter().rect_stroke(
            response.rect,
            egui::CornerRadius::same(2),
            egui::Stroke::new(1.0, palette.border),
            egui::StrokeKind::Inside,
        );
        ui.add_space(8.0);
        ui.label(RichText::new(caption).small().color(palette.text_secondary));
    });
}

/// Fits an image into `available` while preserving aspect ratio and
/// avoiding upscaling beyond its intrinsic logical size.
pub(crate) fn fit_image_size(width: u32, height: u32, available: egui::Vec2) -> egui::Vec2 {
    if width == 0 || height == 0 || available.x <= 0.0 || available.y <= 0.0 {
        return egui::Vec2::ZERO;
    }
    let width = width as f32;
    let height = height as f32;
    let scale = (available.x / width).min(available.y / height).min(1.0);
    egui::vec2(width * scale, height * scale)
}

/// Converts a [`PreviewModel`] into a single `LayoutJob`.
///
/// Dim lines (headers, gaps) render in secondary text and italics; content
/// lines render monospace with soft accent backgrounds over match ranges
/// (byte offsets clamped to char boundaries).
pub fn to_layout_job(model: &PreviewModel, font_size: f32, palette: Palette) -> LayoutJob {
    let mono = egui::FontId::monospace(font_size);
    let normal = TextFormat {
        font_id: mono.clone(),
        color: palette.text_primary,
        ..Default::default()
    };
    let dim = TextFormat {
        font_id: mono.clone(),
        color: palette.text_secondary,
        italics: true,
        ..Default::default()
    };
    let matched = TextFormat {
        font_id: mono.clone(),
        color: palette.text_primary,
        background: palette.accent_soft,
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
