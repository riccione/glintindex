//! Preview rendering tests.
//!
//! Verifies the egui `LayoutJob` rendering of the preview model:
//! headers, gap markers, match highlights, and placeholder behavior.
//! The model itself is covered by `preview_model` unit tests.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::text::LayoutSection;
use glintindex_core::{Encoding, HighlightedMatch, PreviewLine as CoreLine, PreviewOutput};

use crate::preview_model::{LineStyle, build_preview_model};
use crate::theme::Palette;
use crate::ui::preview::{PLACEHOLDER_TEXT, fit_image_size, to_layout_job};

use super::{run_ui, setup_test_app, wait_for_preview};

/// Extracts a section's slice of the job text (byte offsets via `ByteIndex`).
fn section_text<'a>(job: &'a eframe::egui::text::LayoutJob, section: &LayoutSection) -> &'a str {
    let start = usize::from(section.byte_range.start);
    let end = usize::from(section.byte_range.end);
    &job.text[start..end]
}

fn output(lines: Vec<CoreLine>) -> PreviewOutput {
    PreviewOutput {
        path: PathBuf::from("/test/file.txt"),
        lines,
        truncated: false,
        encoding: Encoding::Utf8,
        is_binary: false,
        error: None,
        original_size: 100,
    }
}

fn line(number: usize, text: &str, matches: Vec<(usize, usize)>) -> CoreLine {
    CoreLine {
        line_number: number,
        text: text.to_string(),
        syntax_spans: vec![],
        match_highlights: matches
            .into_iter()
            .map(|(start, end)| HighlightedMatch {
                start,
                end,
                text: text[start..end].to_string(),
            })
            .collect(),
    }
}

#[test]
fn test_layout_job_contains_path_header_and_content() {
    let model = build_preview_model(&output(vec![line(1, "hello world", vec![])]));
    let job = to_layout_job(&model, 14.0, Palette::LIGHT);

    assert!(job.text.contains("// File path: /test/file.txt"));
    assert!(job.text.contains("hello world"));
    assert!(job.text.contains("   1 "));
}

#[test]
fn test_layout_job_truncation_header() {
    let mut out = output(vec![line(1, "content", vec![])]);
    out.truncated = true;
    out.original_size = 4242;
    let model = build_preview_model(&out);
    let job = to_layout_job(&model, 14.0, Palette::LIGHT);
    assert!(job.text.contains("4242"));
    assert!(job.text.contains("// Preview truncated"));
}

#[test]
fn test_layout_job_match_ranges_get_highlight_background() {
    let model = build_preview_model(&output(vec![line(1, "hello world", vec![(6, 11)])]));
    let job = to_layout_job(&model, 14.0, Palette::LIGHT);

    let highlighted: Vec<&str> = job
        .sections
        .iter()
        .filter(|s| s.format.background == Palette::LIGHT.accent_soft)
        .map(|s| section_text(&job, s))
        .collect();
    assert_eq!(highlighted, vec!["world"]);
}

#[test]
fn test_layout_job_dim_headers_use_weak_color() {
    let model = build_preview_model(&output(vec![]));
    let job = to_layout_job(&model, 14.0, Palette::LIGHT);

    let first = &job.sections[0];
    assert_eq!(first.format.color, Palette::LIGHT.text_secondary);
    assert!(first.format.italics);
}

#[test]
fn test_layout_job_gap_marker_dim() {
    let model = build_preview_model(&output(vec![line(2, "a", vec![]), line(10, "b", vec![])]));
    assert!(model.lines.iter().any(|l| l.text == "…"));
    let job = to_layout_job(&model, 14.0, Palette::LIGHT);
    let gap_section = job
        .sections
        .iter()
        .find(|s| section_text(&job, s).trim_end() == "…")
        .expect("gap section present");
    assert_eq!(gap_section.format.color, Palette::LIGHT.text_secondary);
}

#[test]
fn test_layout_job_multibyte_match_offsets() {
    // "héllo wörld": "wörld" at bytes 7..13.
    let model = build_preview_model(&output(vec![line(1, "héllo wörld", vec![(7, 13)])]));
    let job = to_layout_job(&model, 14.0, Palette::LIGHT);
    let highlighted: Vec<&str> = job
        .sections
        .iter()
        .filter(|s| s.format.background == Palette::LIGHT.accent_soft)
        .map(|s| section_text(&job, s))
        .collect();
    assert_eq!(highlighted, vec!["wörld"]);
}

#[test]
fn test_no_selection_shows_placeholder_smoke() {
    let (mut app, _tmp) = setup_test_app();
    assert!(app.preview_model.is_none());
    run_ui(&mut app, 1);
    assert_eq!(PLACEHOLDER_TEXT, "Select a file to preview");
}

#[test]
fn test_selection_then_clear_resets_preview() {
    let (mut app, _tmp) = setup_test_app();
    let doc = glintindex_core::Document::new(
        PathBuf::from("/test/file.txt"),
        10,
        std::time::SystemTime::now(),
        "content".into(),
    );
    app.results
        .push(glintindex_core::SearchResult::new(doc, 1.0, "snip".into()));

    app.select_result(0);
    wait_for_preview(&mut app);
    assert!(app.preview_model.is_some());

    app.clear_results();
    assert!(app.preview_model.is_none(), "cleared query resets preview");

    run_ui(&mut app, 1);
}

#[test]
fn test_preview_layout_rebuilds_when_theme_changes() {
    use glintindex_core::Theme;

    let (mut app, _tmp) = setup_test_app();
    let doc = glintindex_core::Document::new(
        PathBuf::from("/test/file.txt"),
        10,
        std::time::SystemTime::now(),
        "content".into(),
    );
    app.results
        .push(glintindex_core::SearchResult::new(doc, 1.0, "snip".into()));
    app.select_result(0);
    wait_for_preview(&mut app);
    app.view = crate::app::View::Main;
    app.service.set_theme(Theme::Light).unwrap();
    app.applied_theme = None;

    let ctx = eframe::egui::Context::default();
    let frame = |app: &mut crate::app::GlintApp| {
        let out = ctx.run_ui(eframe::egui::RawInput::default(), |ui| app.ui(ui));
        out.drop_without_applying_deltas();
    };

    // Let the first frame apply the selected theme to the context.
    frame(&mut app);
    frame(&mut app);
    assert_eq!(
        app.preview_layout
            .as_ref()
            .expect("layout cached after light frame")
            .job
            .sections[0]
            .format
            .color,
        Palette::LIGHT.text_secondary
    );

    app.service.set_theme(Theme::Dark).unwrap();
    app.applied_theme = None;
    frame(&mut app);
    frame(&mut app);
    assert_eq!(
        app.preview_layout
            .as_ref()
            .expect("layout cached after dark frame")
            .job
            .sections[0]
            .format
            .color,
        Palette::DARK.text_secondary
    );
}

#[test]
fn test_preview_layout_is_reused_across_frames() {
    let (mut app, _tmp) = setup_test_app();
    let doc = glintindex_core::Document::new(
        PathBuf::from("/test/file.txt"),
        10,
        std::time::SystemTime::now(),
        "content".into(),
    );
    app.results
        .push(glintindex_core::SearchResult::new(doc, 1.0, "snip".into()));
    app.select_result(0);
    wait_for_preview(&mut app);
    app.view = crate::app::View::Main;

    run_ui(&mut app, 1);
    let first = Arc::as_ptr(
        &app.preview_layout
            .as_ref()
            .expect("layout cached after frame")
            .job,
    );
    run_ui(&mut app, 1);
    let second = Arc::as_ptr(
        &app.preview_layout
            .as_ref()
            .expect("layout still cached")
            .job,
    );
    assert_eq!(first, second, "unchanged preview must reuse its layout job");

    app.invalidate_preview();
    assert!(app.preview_layout.is_none());
}

#[test]
fn test_metadata_only_image_loads_image_preview() {
    let (mut app, _tmp) = setup_test_app();
    let image_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../glintindex-core/tests/fixtures/sample_exif.jpg");
    let file_size = std::fs::metadata(&image_path)
        .expect("fixture exists")
        .len();
    let doc = glintindex_core::Document::metadata_only(
        image_path,
        file_size,
        std::time::SystemTime::now(),
    );
    app.results
        .push(glintindex_core::SearchResult::new(doc, 1.0, "snip".into()));
    app.view = crate::app::View::Main;

    app.select_result(0);
    assert!(app.preview_loading, "image decode runs on the worker");
    wait_for_preview(&mut app);

    let image = app.preview_image.as_ref().expect("decoded image applied");
    assert_eq!((image.width, image.height), (640, 480));
    assert!(app.preview_model.is_none());

    run_ui(&mut app, 2);
    assert!(app.preview_texture.is_some(), "image uploaded to a texture");

    app.clear_results();
    assert!(app.preview_image.is_none());
    assert!(app.preview_texture.is_none());
}

#[test]
fn test_corrupt_image_shows_text_fallback() {
    let (mut app, tmp) = setup_test_app();
    let path = tmp.path().join("broken.png");
    std::fs::write(&path, b"not an image").unwrap();
    let doc = glintindex_core::Document::metadata_only(path, 12, std::time::SystemTime::now());
    app.results
        .push(glintindex_core::SearchResult::new(doc, 1.0, "snip".into()));

    app.select_result(0);
    wait_for_preview(&mut app);

    assert!(app.preview_image.is_none());
    let model = app.preview_model.as_ref().expect("fallback model");
    assert!(
        model
            .lines
            .iter()
            .any(|line| line.text.contains("Image preview unavailable"))
    );
}

#[test]
fn test_fit_image_size_preserves_aspect_and_avoids_upscaling() {
    let wide = fit_image_size(1000, 500, eframe::egui::vec2(300.0, 300.0));
    assert!((wide.x - 300.0).abs() < 0.01);
    assert!((wide.y - 150.0).abs() < 0.01);

    let tall = fit_image_size(500, 1000, eframe::egui::vec2(300.0, 300.0));
    assert!((tall.x - 150.0).abs() < 0.01);
    assert!((tall.y - 300.0).abs() < 0.01);

    let small = fit_image_size(100, 50, eframe::egui::vec2(300.0, 300.0));
    assert_eq!(small, eframe::egui::vec2(100.0, 50.0));
    assert_eq!(
        fit_image_size(0, 10, eframe::egui::vec2(100.0, 100.0)),
        eframe::egui::vec2(0.0, 0.0)
    );
}

#[test]
fn test_metadata_only_preview_placeholder_line() {
    let (mut app, _tmp) = setup_test_app();
    let mut doc = glintindex_core::Document::new(
        PathBuf::from("/test/bin.dat"),
        10,
        std::time::SystemTime::now(),
        String::new(),
    );
    doc.is_metadata_only = true;
    app.results
        .push(glintindex_core::SearchResult::new(doc, 1.0, String::new()));

    app.select_result(0);
    let model = app.preview_model.as_ref().unwrap();
    assert!(
        model
            .lines
            .iter()
            .any(|l| l.text.contains("Preview unavailable")),
        "metadata-only files show a placeholder line"
    );
    assert_eq!(
        model.lines[0].style,
        LineStyle::Dim,
        "path header still first"
    );
}
