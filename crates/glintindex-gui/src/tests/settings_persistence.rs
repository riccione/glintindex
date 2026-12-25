//! Settings persistence tests.
//!
//! Covers config writes/reads for theme, font size, index-on-startup,
//! folders, and ignored folders — mostly service-level, plus the
//! settings-view wiring that persists changes and the font-scaled
//! sidebar width.

use eframe::egui::{self, Color32, TextStyle};
use glintindex_core::Theme;

use super::{panel_id, run_ui, setup_test_app, setup_test_service};

/// Runs `frames` headless frames on a fresh context and returns the
/// persisted settings-nav panel width together with the context (for
/// follow-up font/text measurements against the same fonts).
fn settings_nav_width(app: &mut crate::app::GlintApp, frames: usize) -> (f32, egui::Context) {
    let ctx = egui::Context::default();
    let mut nav_id = None;
    for _ in 0..frames {
        let out = ctx.run_ui(egui::RawInput::default(), |ui| {
            nav_id = Some(panel_id(ui, "settings_nav"));
            app.ui(ui);
        });
        out.drop_without_applying_deltas();
    }
    let width = egui::PanelState::load(&ctx, nav_id.expect("ran at least one frame"))
        .expect("settings nav panel state persisted")
        .size()
        .x;
    (width, ctx)
}

/// No-wrap width of the longest settings page label at the context's
/// active Body font.
fn longest_label_width(ctx: &egui::Context) -> f32 {
    let theme = match ctx.system_theme() {
        Some(egui::Theme::Dark) => egui::Theme::Dark,
        _ => egui::Theme::Light,
    };
    let font_id = ctx
        .style_of(theme)
        .text_styles
        .get(&TextStyle::Body)
        .cloned()
        .unwrap_or_else(|| egui::FontId::proportional(14.0));
    crate::app::SettingsPage::ALL
        .iter()
        .map(|page| {
            ctx.fonts_mut(|fonts| {
                fonts.layout_no_wrap(page.label().to_owned(), font_id.clone(), Color32::WHITE)
            })
            .size()
            .x
        })
        .fold(0.0, f32::max)
}

#[test]
fn test_theme_persists() {
    let (mut service, _tmp) = setup_test_service();
    service.set_theme(Theme::Dark).unwrap();
    assert_eq!(service.config().theme, Theme::Dark);
    service.set_theme(Theme::Light).unwrap();
    assert_eq!(service.config().theme, Theme::Light);
}

#[test]
fn test_font_size_persists_and_roundtrips() {
    let (mut service, _tmp) = setup_test_service();
    service.set_font_size(18).unwrap();
    assert_eq!(service.config().clamped_font_size(), 18);
}

#[test]
fn test_index_on_startup_roundtrip() {
    let (mut service, _tmp) = setup_test_service();
    service.set_index_on_startup(true).unwrap();
    assert!(service.config().index_on_startup);
    service.set_index_on_startup(false).unwrap();
    assert!(!service.config().index_on_startup);
}

#[test]
fn test_folder_add_enable_disable_remove() {
    let (mut service, tmp) = setup_test_service();
    let folder = tmp.path().join("docs");
    std::fs::create_dir(&folder).unwrap();

    service.add_folder(&folder).unwrap();
    assert_eq!(service.indexed_folders().len(), 1);
    assert!(service.has_enabled_folders());

    service.disable_folder(&folder).unwrap();
    assert!(!service.enabled_folders().iter().any(|f| f.path == folder));

    service.enable_folder(&folder).unwrap();
    assert!(service.enabled_folders().iter().any(|f| f.path == folder));

    service.remove_folder(&folder).unwrap();
    assert!(service.indexed_folders().is_empty());
    assert!(!service.has_enabled_folders());
}

#[test]
fn test_ignored_folder_add_remove() {
    let (mut service, _tmp) = setup_test_service();
    service.add_ignored_folder("node_modules".into()).unwrap();
    assert!(
        service
            .ignored_folders()
            .contains(&"node_modules".to_string())
    );
    service.add_ignored_folder(".*".into()).unwrap();
    assert!(service.ignored_folders().contains(&".*".to_string()));
    assert!(service.add_ignored_folder("*".into()).is_err());
    assert!(service.add_ignored_folder("[bad".into()).is_err());
    service.remove_ignored_folder("node_modules").unwrap();
    assert!(
        !service
            .ignored_folders()
            .contains(&"node_modules".to_string())
    );
}

#[test]
fn test_ignored_patterns_page_renders_validation_error() {
    let (mut app, _tmp) = setup_test_app();
    app.view = crate::app::View::Settings;
    app.settings_page = crate::app::SettingsPage::IgnoredFolders;
    app.ignored_pattern_draft = ".*".to_string();
    app.ignored_pattern_error = Some("test validation error".to_string());
    app.service.add_ignored_folder(".*".into()).unwrap();

    run_ui(&mut app, 2);
    assert_eq!(app.ignored_pattern_draft, ".*");
    assert!(app.service.ignored_folders().contains(&".*".to_string()));
}

#[test]
fn test_ignored_patterns_page_renders_long_patterns() {
    let (mut app, _tmp) = setup_test_app();
    let long_pattern = format!("{}_long_suffix", "nested_directory_pattern_".repeat(8));
    app.service
        .add_ignored_folder(long_pattern.clone())
        .unwrap();
    app.view = crate::app::View::Settings;
    app.settings_page = crate::app::SettingsPage::IgnoredFolders;

    run_ui(&mut app, 2);
    assert!(app.service.ignored_folders().contains(&long_pattern));
}

#[test]
fn test_config_survives_reload() {
    let (mut service, tmp) = setup_test_service();
    service.set_theme(Theme::Dark).unwrap();
    service.set_font_size(20).unwrap();
    let config_path = tmp.path().join("config.toml");

    let reloaded = glintindex_core::config::loader::load(&config_path).unwrap();
    assert_eq!(reloaded.theme, Theme::Dark);
    assert_eq!(reloaded.clamped_font_size(), 20);
}

#[test]
fn test_settings_appearance_click_persists_theme() {
    let (mut app, _tmp) = setup_test_app();
    app.view = crate::app::View::Settings;
    app.settings_page = crate::app::SettingsPage::Appearance;

    // Simulate what the Appearance page does on Dark click.
    app.service.set_theme(Theme::Dark).unwrap();
    app.applied_theme = None;

    run_ui(&mut app, 2);
    assert_eq!(app.service.config().theme, Theme::Dark);
}

#[test]
fn test_indexed_folder_row_geometry_reserves_path_action_gap() {
    use crate::ui::settings::{
        INDEXED_ROW_PATH_ACTION_GAP, INDEXED_ROW_PATH_TRAILING_INSET, INDEXED_ROW_TAG_PATH_GAP,
        ignored_row_metrics, indexed_row_metrics,
    };

    let (row_width, action_width, tag_width) = (700.0_f32, 180.0_f32, 64.0_f32);
    let metrics = indexed_row_metrics(row_width, action_width, tag_width);

    let path_left = tag_width + INDEXED_ROW_TAG_PATH_GAP;
    let path_right = path_left + metrics.path_width;
    let actions_left = row_width - action_width;
    assert!(
        path_right + INDEXED_ROW_PATH_ACTION_GAP <= actions_left + f32::EPSILON,
        "path must leave a clear gap before the action cluster"
    );
    assert!(metrics.label_width >= 0.0);
    assert!(
        metrics.label_width <= metrics.path_width - INDEXED_ROW_PATH_TRAILING_INSET + f32::EPSILON
    );
    assert!(metrics.left_width <= row_width);

    let ignored = ignored_row_metrics(700.0, 100.0);
    let pattern_right = ignored.path_width;
    let remove_left = 700.0 - 100.0;
    assert!(
        pattern_right + INDEXED_ROW_PATH_ACTION_GAP <= remove_left + f32::EPSILON,
        "pattern must leave a clear gap before Remove"
    );
    assert!(ignored.label_width >= 0.0);
}

#[test]
fn test_indexed_folders_page_renders_long_paths() {
    let (mut app, tmp) = setup_test_app();
    let long_folder = tmp
        .path()
        .join("a_really_long_folder_name_that_should_truncate_inside_the_indexed_folders_row");
    std::fs::create_dir_all(&long_folder).unwrap();
    app.service.add_folder(&long_folder).unwrap();
    app.view = crate::app::View::Settings;
    app.settings_page = crate::app::SettingsPage::IndexedFolders;

    run_ui(&mut app, 2);
    assert!(
        app.service
            .indexed_folders()
            .iter()
            .any(|folder| folder.path == long_folder),
        "folder remains listed after rendering the row"
    );
}

#[test]
fn test_indexed_folder_containment_error_is_renderable() {
    let (mut app, tmp) = setup_test_app();
    let parent = tmp.path().join("parent");
    let child = parent.join("child");
    std::fs::create_dir_all(&child).unwrap();
    app.service.add_folder(&parent).unwrap();
    let error = app.service.add_folder(&child).unwrap_err();
    assert!(error.to_string().contains("covered by"));
    app.indexed_folder_error = Some(error.to_string());
    app.view = crate::app::View::Settings;
    app.settings_page = crate::app::SettingsPage::IndexedFolders;

    run_ui(&mut app, 2);
    assert!(
        app.indexed_folder_error
            .as_deref()
            .is_some_and(|message| message.contains("covered by"))
    );
}

#[test]
fn test_image_metadata_toggle_persists_through_service() {
    let (mut app, _tmp) = setup_test_app();
    assert!(!app.service.extract_image_metadata());
    app.service.set_extract_image_metadata(true).unwrap();
    assert!(app.service.extract_image_metadata());

    app.view = crate::app::View::Settings;
    app.settings_page = crate::app::SettingsPage::FileFormats;
    run_ui(&mut app, 2);
    assert!(app.service.extract_image_metadata());
}

#[test]
fn test_file_formats_page_renders_custom_and_builtin_formats() {
    let (mut app, _tmp) = setup_test_app();
    app.view = crate::app::View::Settings;
    app.settings_page = crate::app::SettingsPage::FileFormats;

    app.service.set_indexed_extensions(&["txt".into()]).unwrap();
    app.service.add_indexed_extension("tex").unwrap();
    app.format_extension_draft = "rs".to_string();
    assert!(
        app.service
            .indexed_extensions()
            .contains(&"tex".to_string())
    );

    run_ui(&mut app, 2);
    assert_eq!(app.format_extension_draft, "rs");
    assert!(
        app.service
            .indexed_extensions()
            .contains(&"txt".to_string())
    );
}

#[test]
fn test_index_page_renders_index_size_and_last_run() {
    let (mut app, _tmp) = setup_test_app();
    app.view = crate::app::View::Settings;
    app.settings_page = crate::app::SettingsPage::Index;
    app.statistics = Some(
        glintindex_core::ApplicationStatistics::new(12, 2)
            .with_index_size_bytes(5 * 1024 * 1024)
            .with_last_indexing_result(glintindex_core::app::IndexingResult::new(
                3, 20, 10, 2, 5, 1, 1, 0,
            )),
    );

    run_ui(&mut app, 2);
    assert_eq!(app.settings_page, crate::app::SettingsPage::Index);
    let stats = app.statistics.as_ref().expect("statistics remain loaded");
    assert_eq!(stats.index_size_bytes, 5 * 1024 * 1024);
}

#[test]
fn test_refresh_statistics_reads_current_index() {
    let (mut app, _tmp) = setup_test_app();
    app.refresh_statistics();
    super::wait_for_statistics(&mut app);
    let stats = app.statistics.as_ref().expect("statistics available");
    assert_eq!(stats.indexed_documents, 0);
    assert!(stats.index_size_bytes > 0);
}

#[test]
fn test_clear_index_runs_without_blocking_and_refreshes_statistics() {
    use glintindex_core::traits::{DocumentIndexer, SearchEngine};

    let (mut app, _tmp) = setup_test_app();
    {
        let handle = app.service.index_service_handle();
        let service = handle.lock().unwrap();
        service
            .add_document(&glintindex_core::Document::new(
                std::path::PathBuf::from("/tmp/to-clear.txt"),
                5,
                std::time::SystemTime::now(),
                "clear".to_string(),
            ))
            .unwrap();
        service.commit().unwrap();
        service.reload_reader().unwrap();
    }

    app.refresh_statistics();
    super::wait_for_statistics(&mut app);
    assert_eq!(app.statistics.as_ref().unwrap().indexed_documents, 1);

    app.start_index_job(crate::app::IndexJob::Clear);
    assert!(matches!(app.poll, Some(crate::app::PollKind::Clear)));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while app.progress_active && std::time::Instant::now() < deadline {
        run_ui(&mut app, 1);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    run_ui(&mut app, 1);
    super::wait_for_statistics(&mut app);

    assert!(!app.progress_active);
    assert_eq!(app.statistics.as_ref().unwrap().indexed_documents, 0);
    let handle = app.service.index_service_handle();
    let service = handle.lock().unwrap();
    assert_eq!(
        service
            .search(&glintindex_core::SearchQuery::new("clear"))
            .unwrap()
            .total,
        0
    );
}

#[test]
fn test_statistics_refresh_does_not_block_while_index_locked() {
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    let (mut app, _tmp) = setup_test_app();
    app.statistics =
        Some(glintindex_core::ApplicationStatistics::new(777, 0).with_index_size_bytes(0));

    let handle = app.service.index_service_handle();
    let (locked_tx, locked_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let holder = std::thread::spawn(move || {
        let _guard = handle.lock().unwrap();
        locked_tx.send(()).unwrap();
        let _ = release_rx.recv_timeout(Duration::from_secs(3));
    });
    locked_rx.recv().unwrap();

    let started = Instant::now();
    app.refresh_statistics();
    crate::tests::run_ui(&mut app, 1);
    app.refresh_statistics();
    crate::tests::run_ui(&mut app, 1);
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "statistics refresh blocked the UI while the index lock was held"
    );
    assert!(app.statistics_loading, "refresh remains pending");
    let cached = app.statistics.as_ref().expect("cached statistics retained");
    assert_eq!(cached.indexed_documents, 777);

    release_tx.send(()).unwrap();
    holder.join().unwrap();
    super::wait_for_statistics(&mut app);

    assert!(!app.statistics_loading);
    let refreshed = app.statistics.as_ref().expect("statistics refreshed");
    assert_eq!(refreshed.indexed_documents, 0);
    assert!(refreshed.index_size_bytes > 0);
}

#[test]
fn test_settings_view_navigates_pages() {
    let (mut app, _tmp) = setup_test_app();
    app.view = crate::app::View::Settings;
    for page in crate::app::SettingsPage::ALL {
        app.settings_page = page;
        run_ui(&mut app, 1);
        assert_eq!(app.settings_page, page);
    }
}

#[test]
fn test_leave_settings_returns_to_main_or_empty() {
    let (mut app, _tmp) = setup_test_app();
    app.view = crate::app::View::Settings;

    // No folders → empty view.
    app.leave_settings();
    assert_eq!(app.view, crate::app::View::Empty);

    // With folders → main view.
    let folder = std::env::temp_dir().join("glintindex-test-folders");
    std::fs::create_dir_all(&folder).unwrap();
    app.service.add_folder(&folder).unwrap();
    app.view = crate::app::View::Settings;
    app.leave_settings();
    assert_eq!(app.view, crate::app::View::Main);
    let _ = app.service.remove_folder(&folder);
}

#[test]
fn test_settings_nav_fits_longest_label_at_max_font() {
    let (mut app, _tmp) = setup_test_app();
    app.service.set_font_size(32).unwrap();
    app.applied_theme = None;
    app.view = crate::app::View::Settings;

    // Several frames so the theme applied in frame 1 is visible to the
    // root Ui style from frame 2 onward.
    let (width, ctx) = settings_nav_width(&mut app, 3);

    let longest = longest_label_width(&ctx);
    assert!(
        longest > 100.0,
        "measurement sanity: longest label at font 32 is substantial (got {longest})"
    );
    let row_padding = ctx.style_of(egui::Theme::Light).spacing.button_padding.x * 2.0;
    assert!(
        width >= longest + row_padding,
        "nav width {width} must fit longest label {longest} + row padding {row_padding} at font 32"
    );
    assert!(width <= 420.0, "nav width stays within the clamp");
}

#[test]
fn test_settings_nav_width_scales_with_font_size() {
    let (mut app, _tmp) = setup_test_app();
    app.view = crate::app::View::Settings;

    app.service.set_font_size(8).unwrap();
    app.applied_theme = None;
    let (small, _) = settings_nav_width(&mut app, 3);

    app.service.set_font_size(32).unwrap();
    app.applied_theme = None;
    let (large, _) = settings_nav_width(&mut app, 3);

    assert!(
        (220.0..=420.0).contains(&small),
        "font 8 width in bounds (got {small})"
    );
    assert!(
        (220.0..=420.0).contains(&large),
        "font 32 width in bounds (got {large})"
    );
    assert!(
        large > small,
        "nav width grows with font size ({small} -> {large})"
    );
}

#[test]
fn test_font_size_staged_until_commit() {
    let (mut app, _tmp) = setup_test_app();
    // Render one frame so sync_theme marks the current font as applied.
    run_ui(&mut app, 1);
    let original = app.service.config().clamped_font_size();
    assert!(app.applied_theme.is_some());

    app.stage_font_size(20);
    assert_eq!(app.font_size_draft, Some(20), "draft is staged");
    assert_eq!(
        app.service.config().clamped_font_size(),
        original,
        "staging must not write config"
    );
    assert!(
        app.applied_theme.is_some(),
        "staging must not invalidate the applied theme"
    );

    app.commit_font_size();
    assert_eq!(app.service.config().clamped_font_size(), 20);
    assert_eq!(app.font_size_draft, None, "commit consumes the draft");
    assert!(
        app.applied_theme.is_none(),
        "commit invalidates applied theme so fonts re-apply"
    );
}

#[test]
fn test_font_size_commit_unchanged_value_is_noop() {
    let (mut app, _tmp) = setup_test_app();
    run_ui(&mut app, 1);
    let current = app.service.config().clamped_font_size();
    assert!(app.applied_theme.is_some());

    // Clicking the value box and clicking away without editing.
    app.stage_font_size(current as i32);
    app.commit_font_size();

    assert_eq!(app.font_size_draft, None);
    assert!(
        app.applied_theme.is_some(),
        "committing an unchanged value must not force a font re-apply"
    );
}

#[test]
fn test_font_size_discard_reverts_staged_value() {
    let (mut app, _tmp) = setup_test_app();
    let original = app.service.config().clamped_font_size();

    app.stage_font_size(20);
    app.discard_font_size(); // Escape path: drop before leave_settings.
    assert_eq!(app.font_size_draft, None);

    app.leave_settings();
    assert_eq!(
        app.service.config().clamped_font_size(),
        original,
        "discarded draft must never reach config"
    );
}

#[test]
fn test_leave_settings_commits_pending_font_size() {
    let (mut app, _tmp) = setup_test_app();
    app.view = crate::app::View::Settings;

    // Back button / nav click: leaving counts as "clicked outside".
    app.stage_font_size(20);
    app.leave_settings();

    assert_eq!(app.service.config().clamped_font_size(), 20);
    assert_eq!(app.font_size_draft, None);
}

#[test]
fn test_font_size_draft_self_heals_on_appearance_render() {
    let (mut app, _tmp) = setup_test_app();
    app.view = crate::app::View::Settings;
    app.settings_page = crate::app::SettingsPage::Appearance;

    // A draft left over from an interaction that ended without a
    // release/blur event applies on the next appearance render.
    app.stage_font_size(20);
    run_ui(&mut app, 1);

    assert_eq!(app.service.config().clamped_font_size(), 20);
    assert_eq!(app.font_size_draft, None);
    assert!(app.applied_theme.is_none());
}
