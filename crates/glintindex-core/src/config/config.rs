use std::path::PathBuf;

use crate::config::defaults;
use crate::model::IndexedFolder;

/// Visual theme preference.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Light color scheme.
    Light,
    /// Dark color scheme.
    Dark,
    /// Follow the system preference.
    #[default]
    System,
}

/// Application configuration.
///
/// Holds all persistent settings for the GlintIndex application.
/// The configuration is serializable to TOML and can be loaded from
/// disk or created with sensible defaults.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AppConfig {
    /// Folders to be indexed.
    pub indexed_folders: Vec<IndexedFolder>,
    /// Folder names or patterns to exclude from indexing.
    pub ignored_folders: Vec<String>,
    /// File extensions that are indexed, without leading dots.
    ///
    /// Missing in older configuration files, in which case the built-in
    /// parser extensions are used.
    #[serde(default = "default_indexed_extensions")]
    pub indexed_extensions: Vec<String>,
    /// Directory where the search index is stored.
    pub index_directory: PathBuf,
    /// Visual theme preference.
    pub theme: Theme,
    /// Maximum number of characters in a preview snippet.
    pub max_preview_size: usize,
    /// Number of context lines shown above and below each search match
    /// in the preview pane.
    ///
    /// When the query is empty or matches no literal substring, the
    /// preview falls back to the leading lines of the file instead.
    /// Default: 3.
    #[serde(default = "default_preview_context_lines")]
    pub preview_context_lines: usize,
    /// Recent search queries, newest first.
    #[serde(default)]
    pub recent_searches: Vec<String>,
    /// Application font size in pixels.
    ///
    /// Controls the base font size for all UI elements.
    /// Valid range: 8–32. Default: 12.
    #[serde(default = "default_font_size")]
    pub font_size: u32,
    /// Split ratio for the main window's Results/Preview panes.
    ///
    /// Stored as a percentage (0–100) to avoid f32 precision issues.
    /// A value of 50 means equal widths. Range: 15–85.
    /// Default: 50.
    ///
    /// Legacy: the GUI now stores the sidebar width in pixels
    /// ([`AppConfig::main_split_width`]); this ratio is only consulted
    /// when the pixel width is unset (0) and is kept in sync for older
    /// builds.
    #[serde(default = "default_main_split_ratio")]
    pub main_split_ratio: u32,
    /// Left sidebar width in pixels as last dragged by the user.
    ///
    /// `0` means unset — the width is derived from
    /// [`AppConfig::main_split_ratio`] instead (GTK-era configs).
    /// Written by the GUI when the divider is dragged; window resize
    /// and startup never touch it.
    /// Default: 0.
    #[serde(default)]
    pub main_split_width: u32,
    /// Number of documents to accumulate before committing the index.
    ///
    /// Incremental commits improve crash resilience, reduce peak memory,
    /// and make partial indexing results searchable during long scans.
    /// Set to 0 to disable incremental commits (single commit at end).
    /// Default: 500.
    #[serde(default = "default_commit_interval")]
    pub commit_interval: usize,
    /// Whether the GUI starts indexing automatically at startup.
    ///
    /// When enabled, opening the GUI kicks off a background indexing
    /// job so the index stays fresh across sessions.
    /// Default: true.
    #[serde(default = "default_index_on_startup")]
    pub index_on_startup: bool,
    /// Whether searches tolerate single-character typos (fuzzy matching).
    ///
    /// When disabled, searches still match partial words (starts-with)
    /// but only against exact index terms — no distance-1 neighbors.
    /// Default: true.
    #[serde(default = "default_fuzzy_search")]
    pub fuzzy_search: bool,
    /// Logging configuration.
    #[serde(default)]
    pub logging: LoggingSettings,
    /// Indexing configuration.
    #[serde(default)]
    pub indexing: IndexingSettings,
    /// Pagination configuration.
    #[serde(default)]
    pub pagination: PaginationSettings,
}

/// Returns the default indexed extensions for deserialization.
fn default_indexed_extensions() -> Vec<String> {
    defaults::default_indexed_extensions()
}

/// Returns the default font size for deserialization.
fn default_font_size() -> u32 {
    12
}

/// Returns the default preview context line count for deserialization.
fn default_preview_context_lines() -> usize {
    3
}

/// Returns the default main split ratio for deserialization.
///
/// Returns 50 (representing 0.50 as a percentage).
fn default_main_split_ratio() -> u32 {
    50
}

/// Returns the default commit interval for deserialization.
///
/// Returns 500 documents between incremental commits.
fn default_commit_interval() -> usize {
    500
}

/// Returns the default startup auto-index preference for deserialization.
fn default_index_on_startup() -> bool {
    true
}

/// Returns the default fuzzy-search preference for deserialization.
fn default_fuzzy_search() -> bool {
    true
}

/// Returns the default logging level for deserialization.
fn default_logging_level() -> String {
    "error".to_string()
}

/// Returns the default max retention days for deserialization.
fn default_max_retention_days() -> u64 {
    7
}

/// Returns the default max file size in megabytes for deserialization.
fn default_max_file_size_mb() -> u64 {
    50
}

/// Returns the default parser timeout in seconds for deserialization.
fn default_parser_timeout_secs() -> u64 {
    10
}

/// Returns the default page size for deserialization.
fn default_page_size() -> usize {
    20
}

/// Returns the default max page size for deserialization.
fn default_max_page_size() -> usize {
    100
}

/// Logging configuration.
///
/// Controls log level, output destination, and log file retention.
/// The log level is resolved with the following priority (highest to lowest):
/// 1. `RUST_LOG` environment variable
/// 2. `--verbose` CLI flag (forces DEBUG)
/// 3. This `level` setting in `config.toml`
/// 4. Hardcoded default: `error`
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LoggingSettings {
    /// Log level: "off", "error", "warn", "info", "debug", "trace".
    #[serde(default = "default_logging_level")]
    pub level: String,
    /// Automatically delete log files older than N days on startup.
    #[serde(default = "default_max_retention_days")]
    pub max_retention_days: u64,
}

impl Default for LoggingSettings {
    fn default() -> Self {
        Self {
            level: default_logging_level(),
            max_retention_days: default_max_retention_days(),
        }
    }
}

/// Indexing configuration.
///
/// Controls limits for file processing during indexing to prevent
/// excessive resource usage on pathological files.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct IndexingSettings {
    /// Skip text extraction for files larger than N megabytes.
    /// The file is still indexed by path and filename (metadata-only).
    #[serde(default = "default_max_file_size_mb")]
    pub max_file_size_mb: u64,
    /// Maximum time allowed to parse a single document in seconds.
    /// If parsing exceeds this, the file is indexed metadata-only.
    #[serde(default = "default_parser_timeout_secs")]
    pub parser_timeout_secs: u64,
    /// Whether to extract safe descriptive EXIF fields from images.
    ///
    /// Disabled by default; images are always searchable by filename/path.
    #[serde(default)]
    pub extract_image_metadata: bool,
}

impl Default for IndexingSettings {
    fn default() -> Self {
        Self {
            max_file_size_mb: default_max_file_size_mb(),
            parser_timeout_secs: default_parser_timeout_secs(),
            extract_image_metadata: false,
        }
    }
}

/// Configuration settings for search result pagination.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PaginationSettings {
    /// Default number of results returned per page.
    #[serde(default = "default_page_size")]
    pub default_page_size: usize,

    /// Maximum allowable limit per page (upper bound guard).
    #[serde(default = "default_max_page_size")]
    pub max_page_size: usize,
}

impl Default for PaginationSettings {
    fn default() -> Self {
        Self {
            default_page_size: default_page_size(),
            max_page_size: default_max_page_size(),
        }
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            indexed_folders: Vec::new(),
            ignored_folders: defaults::default_ignored_folders(),
            indexed_extensions: defaults::default_indexed_extensions(),
            index_directory: defaults::default_index_directory(),
            theme: Theme::default(),
            max_preview_size: defaults::default_max_preview_size(),
            preview_context_lines: default_preview_context_lines(),
            recent_searches: Vec::new(),
            font_size: default_font_size(),
            main_split_ratio: default_main_split_ratio(),
            main_split_width: 0,
            commit_interval: default_commit_interval(),
            index_on_startup: default_index_on_startup(),
            fuzzy_search: default_fuzzy_search(),
            logging: LoggingSettings::default(),
            indexing: IndexingSettings::default(),
            pagination: PaginationSettings::default(),
        }
    }
}

impl AppConfig {
    /// Returns only the enabled indexed folders.
    pub fn enabled_folders(&self) -> Vec<&IndexedFolder> {
        self.indexed_folders.iter().filter(|f| f.enabled).collect()
    }

    /// Returns enabled folders that are not covered by another enabled folder.
    ///
    /// This is the effective set used for scanning and filesystem watching.
    pub fn effective_enabled_folders(&self) -> Vec<PathBuf> {
        super::folders::effective_enabled_folders(&self.indexed_folders)
    }

    /// Returns `true` if the given directory name matches an ignore pattern.
    pub fn is_ignored(&self, name: &str) -> bool {
        super::ignore::IgnoreMatcher::new(&self.ignored_folders).should_ignore_name(name, true)
    }

    /// Adds a query to the recent searches list.
    ///
    /// Moves the query to the front if it already exists.
    /// Trims whitespace and ignores empty queries.
    /// Limits the list to 20 entries maximum.
    pub fn add_recent_search(&mut self, query: String) {
        let trimmed = query.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        self.recent_searches.retain(|s| s != &trimmed);
        self.recent_searches.insert(0, trimmed);
        self.recent_searches.truncate(20);
    }

    /// Returns a reference to the recent searches list.
    pub fn recent_searches(&self) -> &[String] {
        &self.recent_searches
    }

    /// Returns a clamped font size within the valid range (8–32).
    pub fn clamped_font_size(&self) -> u32 {
        self.font_size.clamp(8, 32)
    }

    /// Returns the main split ratio as a float, clamped to [0.15, 0.85].
    pub fn main_split_ratio_f32(&self) -> f32 {
        (self.main_split_ratio as f32 / 100.0).clamp(0.15, 0.85)
    }

    /// Returns the left sidebar width in pixels.
    ///
    /// Uses the stored pixel width when set; otherwise derives it from
    /// the legacy ratio (percent of the GTK 1000pt reference window:
    /// ratio 50 → 500px).
    pub fn main_split_width(&self) -> u32 {
        if self.main_split_width > 0 {
            self.main_split_width
        } else {
            self.main_split_ratio * 10
        }
    }

    /// Returns the preview context line count, clamped to [0, 50].
    pub fn clamped_preview_context_lines(&self) -> usize {
        self.preview_context_lines.clamp(0, 50)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config() {
        let config = AppConfig::default();
        assert!(config.indexed_folders.is_empty());
        assert!(!config.ignored_folders.is_empty());
        assert_eq!(config.max_preview_size, 200);
        assert_eq!(config.preview_context_lines, 3);
        assert_eq!(config.theme, Theme::System);
        assert!(config.recent_searches.is_empty());
        assert_eq!(config.font_size, 12);
        assert_eq!(config.commit_interval, 500);
        assert!(config.index_on_startup);
        assert!(config.fuzzy_search);
        assert_eq!(config.main_split_width, 0);
        assert_eq!(config.logging.level, "error");
        assert_eq!(config.logging.max_retention_days, 7);
        assert_eq!(config.indexing.max_file_size_mb, 50);
        assert_eq!(config.indexing.parser_timeout_secs, 10);
        assert_eq!(config.pagination.default_page_size, 20);
        assert_eq!(config.pagination.max_page_size, 100);
    }

    #[test]
    fn enabled_folders() {
        let config = AppConfig {
            indexed_folders: vec![
                IndexedFolder::enabled(PathBuf::from("/a")),
                IndexedFolder::disabled(PathBuf::from("/b")),
                IndexedFolder::enabled(PathBuf::from("/c")),
            ],
            ..Default::default()
        };
        let enabled = config.enabled_folders();
        assert_eq!(enabled.len(), 2);
        assert_eq!(enabled[0].path, PathBuf::from("/a"));
        assert_eq!(enabled[1].path, PathBuf::from("/c"));
    }

    #[test]
    fn is_ignored() {
        let config = AppConfig::default();
        assert!(config.is_ignored(".git"));
        assert!(config.is_ignored("node_modules"));
        assert!(!config.is_ignored("src"));
    }

    #[test]
    fn roundtrip_serde() {
        let config = AppConfig::default();
        let toml_str = toml::to_string(&config).unwrap();
        let restored: AppConfig = toml::from_str(&toml_str).unwrap();
        assert_eq!(config, restored);
    }

    #[test]
    fn add_recent_search_adds_to_front() {
        let mut config = AppConfig::default();
        config.add_recent_search("hello".to_string());
        config.add_recent_search("world".to_string());
        assert_eq!(config.recent_searches(), &["world", "hello"]);
    }

    #[test]
    fn add_recent_search_removes_duplicates() {
        let mut config = AppConfig::default();
        config.add_recent_search("hello".to_string());
        config.add_recent_search("world".to_string());
        config.add_recent_search("hello".to_string());
        assert_eq!(config.recent_searches(), &["hello", "world"]);
    }

    #[test]
    fn add_recent_search_ignores_empty() {
        let mut config = AppConfig::default();
        config.add_recent_search("".to_string());
        config.add_recent_search("  ".to_string());
        assert!(config.recent_searches().is_empty());
    }

    #[test]
    fn add_recent_search_trims_whitespace() {
        let mut config = AppConfig::default();
        config.add_recent_search("  hello  ".to_string());
        assert_eq!(config.recent_searches(), &["hello"]);
    }

    #[test]
    fn add_recent_search_limits_to_20() {
        let mut config = AppConfig::default();
        for i in 0..25 {
            config.add_recent_search(format!("query{i}"));
        }
        assert_eq!(config.recent_searches().len(), 20);
        assert_eq!(config.recent_searches()[0], "query24");
        assert_eq!(config.recent_searches()[19], "query5");
    }

    #[test]
    fn recent_searches_roundtrip_serde() {
        let mut config = AppConfig::default();
        config.add_recent_search("hello".to_string());
        config.add_recent_search("world".to_string());
        let toml_str = toml::to_string(&config).unwrap();
        let restored: AppConfig = toml::from_str(&toml_str).unwrap();
        assert_eq!(config.recent_searches, restored.recent_searches);
    }

    #[test]
    fn deserialize_missing_pagination_uses_defaults() {
        let toml = r#"
indexed_folders = []
ignored_folders = []
index_directory = "/tmp/test"
theme = "system"
max_preview_size = 200
"#;
        let config: AppConfig = toml::from_str(toml).unwrap();
        assert_eq!(config.pagination.default_page_size, 20);
        assert_eq!(config.pagination.max_page_size, 100);
    }

    #[test]
    fn deserialize_missing_index_on_startup_defaults_true() {
        let toml = r#"
indexed_folders = []
ignored_folders = []
index_directory = "/tmp/test"
theme = "system"
max_preview_size = 200
"#;
        let config: AppConfig = toml::from_str(toml).unwrap();
        assert!(config.index_on_startup);
    }

    #[test]
    fn deserialize_missing_preview_context_lines_defaults_three() {
        let toml = r#"
indexed_folders = []
ignored_folders = []
index_directory = "/tmp/test"
theme = "system"
max_preview_size = 200
"#;
        let config: AppConfig = toml::from_str(toml).unwrap();
        assert_eq!(config.preview_context_lines, 3);
    }

    #[test]
    fn deserialize_custom_preview_context_lines() {
        let toml = r#"
indexed_folders = []
ignored_folders = []
index_directory = "/tmp/test"
theme = "system"
max_preview_size = 200
preview_context_lines = 10
"#;
        let config: AppConfig = toml::from_str(toml).unwrap();
        assert_eq!(config.preview_context_lines, 10);
        assert_eq!(config.clamped_preview_context_lines(), 10);
    }

    #[test]
    fn preview_context_lines_roundtrip_serde() {
        let config = AppConfig {
            preview_context_lines: 7,
            ..Default::default()
        };
        let toml_str = toml::to_string(&config).unwrap();
        let restored: AppConfig = toml::from_str(&toml_str).unwrap();
        assert_eq!(config.preview_context_lines, restored.preview_context_lines);
    }

    #[test]
    fn deserialize_index_on_startup_false() {
        let toml = r#"
indexed_folders = []
ignored_folders = []
index_directory = "/tmp/test"
theme = "system"
max_preview_size = 200
index_on_startup = false
"#;
        let config: AppConfig = toml::from_str(toml).unwrap();
        assert!(!config.index_on_startup);
    }

    #[test]
    fn deserialize_custom_pagination() {
        let toml = r#"
indexed_folders = []
ignored_folders = []
index_directory = "/tmp/test"
theme = "system"
max_preview_size = 200

[pagination]
default_page_size = 50
max_page_size = 200
"#;
        let config: AppConfig = toml::from_str(toml).unwrap();
        assert_eq!(config.pagination.default_page_size, 50);
        assert_eq!(config.pagination.max_page_size, 200);
    }

    #[test]
    fn pagination_roundtrip_serde() {
        let mut config = AppConfig::default();
        config.pagination.default_page_size = 30;
        config.pagination.max_page_size = 150;
        let toml_str = toml::to_string(&config).unwrap();
        let restored: AppConfig = toml::from_str(&toml_str).unwrap();
        assert_eq!(config.pagination, restored.pagination);
    }

    #[test]
    fn main_split_width_defaults_to_zero() {
        assert_eq!(AppConfig::default().main_split_width(), 500);
        let config: AppConfig = toml::from_str(
            "indexed_folders = []\nignored_folders = []\nindex_directory = \"/tmp/t\"\ntheme = \"system\"\nmax_preview_size = 200",
        )
        .unwrap();
        assert_eq!(config.main_split_width, 0, "missing key means unset");
    }

    #[test]
    fn main_split_width_prefers_stored_pixels_over_legacy_ratio() {
        let mut config = AppConfig {
            main_split_ratio: 18,
            ..Default::default()
        };
        assert_eq!(
            config.main_split_width(),
            180,
            "legacy fallback: ratio% of 1000pt"
        );

        config.main_split_width = 430;
        assert_eq!(config.main_split_width(), 430);
    }
}
