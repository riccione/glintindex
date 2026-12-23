//! Shared themed surfaces, buttons, badges, and layout helpers.

use eframe::egui::{self, Align, Layout, RichText, Stroke};

use crate::theme::{Palette, metrics};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    Destructive,
}

/// Card frame using the active UI palette.
pub fn card(ui: &egui::Ui) -> egui::Frame {
    let p = Palette::for_ui(ui);
    egui::Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(egui::CornerRadius::same(metrics::RADIUS_LG))
        .inner_margin(egui::Margin::same(metrics::SPACE_4 as i8))
}

pub fn toolbar_frame(ui: &egui::Ui) -> egui::Frame {
    let p = Palette::for_ui(ui);
    egui::Frame::new()
        .fill(p.surface)
        .inner_margin(egui::Margin::symmetric(
            metrics::SPACE_4 as i8,
            metrics::SPACE_2 as i8,
        ))
}

pub fn recessed(ui: &egui::Ui) -> egui::Frame {
    let p = Palette::for_ui(ui);
    egui::Frame::new()
        .fill(p.surface_recessed)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(egui::CornerRadius::same(metrics::RADIUS_MD))
        .inner_margin(egui::Margin::same(metrics::SPACE_3 as i8))
}

pub fn section_title(ui: &mut egui::Ui, title: &str, subtitle: Option<&str>) {
    let p = Palette::for_ui(ui);
    ui.label(
        RichText::new(title)
            .strong()
            .color(p.text_primary)
            .size(ui.text_style_height(&egui::TextStyle::Body) * 1.05),
    );
    if let Some(subtitle) = subtitle {
        helper_text(ui, subtitle);
    }
}

pub fn helper_text(ui: &mut egui::Ui, text: impl Into<String>) {
    let p = Palette::for_ui(ui);
    let width = readable_width(ui);
    ui.allocate_ui_with_layout(
        egui::vec2(width, 0.0),
        Layout::top_down(Align::LEFT),
        |ui| {
            ui.set_max_width(width);
            ui.add(egui::Label::new(RichText::new(text.into()).color(p.text_secondary)).wrap());
        },
    );
}

pub fn readable_width(ui: &egui::Ui) -> f32 {
    let body = ui
        .style()
        .text_styles
        .get(&egui::TextStyle::Body)
        .map(|font| font.size)
        .unwrap_or(14.0);
    (body * 34.0)
        .clamp(360.0, 760.0)
        .min(ui.available_width().max(120.0))
}

pub fn styled_button(
    ui: &mut egui::Ui,
    label: &str,
    kind: ButtonKind,
    enabled: bool,
) -> egui::Response {
    let p = Palette::for_ui(ui);
    let (fill, stroke, text) = if !enabled {
        (p.disabled_bg, p.disabled_border, p.text_disabled)
    } else {
        match kind {
            ButtonKind::Primary => (p.accent, p.accent, p.on_accent),
            ButtonKind::Secondary => (p.control_bg, p.border_strong, p.text_primary),
            ButtonKind::Ghost => (egui::Color32::TRANSPARENT, p.border, p.text_secondary),
            ButtonKind::Destructive => (p.control_bg, p.destructive_border, p.destructive),
        }
    };
    let button = egui::Button::new(RichText::new(label).color(text))
        .fill(fill)
        .stroke(Stroke::new(1.0, stroke))
        .corner_radius(egui::CornerRadius::same(metrics::RADIUS_SM))
        .min_size(egui::vec2(0.0, metrics::CONTROL_HEIGHT));
    let response = ui.add_enabled(enabled, button);
    focus_ring(ui, &response);
    response
}

pub fn focus_ring(ui: &egui::Ui, response: &egui::Response) {
    if response.has_focus() {
        let p = Palette::for_ui(ui);
        ui.painter().rect_stroke(
            response.rect.expand(2.0),
            egui::CornerRadius::same(metrics::RADIUS_SM),
            Stroke::new(2.0, p.focus_ring),
            egui::StrokeKind::Outside,
        );
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeKind {
    Accent,
    Success,
    Neutral,
}

pub fn badge(ui: &mut egui::Ui, text: &str, kind: BadgeKind) -> egui::Response {
    let p = Palette::for_ui(ui);
    let (fg, bg) = match kind {
        BadgeKind::Accent => (p.accent, p.selection_bg),
        BadgeKind::Success => (p.success, p.surface_recessed),
        BadgeKind::Neutral => (p.text_secondary, p.surface_recessed),
    };
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, fg.gamma_multiply(0.65)))
        .corner_radius(egui::CornerRadius::same(99))
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).small().strong().color(fg));
        })
        .response
}

pub fn empty_state(ui: &mut egui::Ui, glyph: &str, title: &str, body: &str) {
    let p = Palette::for_ui(ui);
    ui.vertical_centered(|ui| {
        ui.add_space(18.0);
        ui.label(RichText::new(glyph).size(28.0).color(p.text_muted));
        ui.add_space(4.0);
        ui.label(RichText::new(title).strong().color(p.text_primary));
        ui.add_space(2.0);
        let width = (ui.available_width() - 24.0).clamp(120.0, 360.0);
        ui.allocate_ui_with_layout(
            egui::vec2(width, 0.0),
            Layout::top_down(Align::Center),
            |ui| {
                ui.add(egui::Label::new(RichText::new(body).color(p.text_secondary)).wrap());
            },
        );
        ui.add_space(12.0);
    });
}

/// Full-width keyboard-focusable list row with truncation and selection styling.
pub fn list_row(ui: &mut egui::Ui, text: &str, selected: bool) -> egui::Response {
    let p = Palette::for_ui(ui);
    let height = 32.0;
    let (rect, mut response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::click(),
    );
    if response.clicked() {
        response.request_focus();
    }
    if response.has_focus()
        && ui.input(|input| {
            input.key_pressed(egui::Key::Enter) || input.key_pressed(egui::Key::Space)
        })
    {
        response.mark_changed();
    }
    let bg = if selected {
        p.selection_bg
    } else if response.hovered() {
        p.control_hover
    } else {
        egui::Color32::TRANSPARENT
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(metrics::RADIUS_SM), bg);
    if selected {
        let bar = egui::Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height()));
        ui.painter().rect_filled(bar, 2.0, p.selection_bar);
    }
    let text_color = if selected {
        p.text_primary
    } else {
        p.text_secondary
    };
    let clip = ui
        .painter()
        .with_clip_rect(rect.shrink2(egui::vec2(10.0, 0.0)));
    let galley = ui.painter().layout_no_wrap(
        text.to_string(),
        egui::FontId::proportional(ui.text_style_height(&egui::TextStyle::Body)),
        text_color,
    );
    clip.galley(
        egui::pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0),
        galley,
        text_color,
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(1.0),
            egui::CornerRadius::same(metrics::RADIUS_SM),
            Stroke::new(2.0, p.focus_ring),
            egui::StrokeKind::Inside,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
