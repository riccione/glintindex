use crate::config::config::AppConfig;
use crate::error::Result;
use std::path::{Path, PathBuf};

/// Loads an [`AppConfig`] from the given TOML file path.
///
/// If the file does not exist, returns the default configuration
/// without writing anything to disk.
///
/// Tilde (`~`) in path fields is expanded to the user's home directory.
///
/// # Errors
///
/// Returns [`GlintIndexError::Config`] if the file exists but
/// cannot be parsed as valid TOML configuration.
pub fn load(path: &Path) -> Result<AppConfig> {
    if !path.exists() {
        return Ok(AppConfig::default());
    }

    let contents = std::fs::read_to_string(path)?;
    let mut config: AppConfig = toml::from_str(&contents)?;
    expand_tilde(&mut config.index_directory);
    config.ignored_folders =
        crate::config::ignore::sanitize_ignore_patterns(&config.ignored_folders);

    let had_extensions = !config.indexed_extensions.is_empty();
    let sanitized = crate::config::extensions::sanitize_extensions(&config.indexed_extensions);
    config.indexed_extensions = if sanitized.is_empty() && had_extensions {
        tracing::warn!(
            target: "glintindex::config",
            "all configured file extensions were invalid; using built-in defaults"
        );
        crate::config::extensions::builtin_extensions()
    } else {
        sanitized
    };
    config.indexed_extensions = migrate_new_default_extension(
        std::mem::take(&mut config.indexed_extensions),
        &crate::config::extensions::builtin_extensions(),
        "doc",
    );
    Ok(config)
}

/// Adds a newly introduced default extension to an untouched default list.
///
/// Customized lists are preserved so a format the user removed is never
/// silently re-enabled.
fn migrate_new_default_extension(
    stored: Vec<String>,
    builtins: &[String],
    added: &str,
) -> Vec<String> {
    if !builtins.iter().any(|ext| ext == added) {
        return stored;
    }
    let previous_defaults: Vec<String> = builtins
        .iter()
        .filter(|ext| ext.as_str() != added)
        .cloned()
        .collect();
    if stored == previous_defaults {
        builtins.to_vec()
    } else {
        stored
    }
}

/// Expands a leading `~` in a path to the user's home directory.
///
/// Checks `$HOME` first, then falls back to `dirs::home_dir()` for
/// cross-platform support (Windows `USERPROFILE`, macOS `/Users/<name>`).
/// If neither is available, the path is returned unchanged.
fn expand_tilde(path: &mut PathBuf) {
    let s = path.to_string_lossy().to_string();
    if let Some(rest) = s.strip_prefix('~') {
        let home = std::env::var("HOME")
            .ok()
            .or_else(|| dirs::home_dir().map(|p| p.to_string_lossy().to_string()));
        if let Some(home) = home {
            *path = PathBuf::from(format!("{home}{rest}"));
        }
    }
}

/// Saves an [`AppConfig`] to the given TOML file path.
///
/// Parent directories are created automatically if they do not exist.
///
/// # Errors
///
/// Returns [`GlintIndexError::Io`] if the file or directories
/// cannot be created, or [`GlintIndexError::Config`] if serialization fails.
pub fn save(path: &Path, config: &AppConfig) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let contents = toml::to_string_pretty(config)?;
    std::fs::write(path, contents)?;
    Ok(())
}

/// Returns the default index directory path for the current platform.
fn default_index_directory_display() -> String {
    crate::config::defaults::default_index_directory()
        .to_string_lossy()
        .to_string()
}

/// Generates the default configuration file content with the
/// platform-specific index directory path.
fn default_extensions_toml() -> String {
    let mut out = String::from("[\n");
    for extension in crate::config::extensions::builtin_extensions() {
        out.push_str(&format!("  \"{extension}\",\n"));
    }
    out.push(']');
    out
}

fn default_config_content() -> String {
    let index_dir = default_index_directory_display();
    let indexed_extensions = default_extensions_toml();
    format!(
        r#"# GlintIndex Configuration
#
# Edit this file to configure which folders are indexed.
# After changes, run `glintindex index` to update the search index.

# Folders to be indexed.
# Add your own entries below, for example:
#   {{ path = "/home/user/documents", enabled = true }}
indexed_folders = []

# File and directory names to exclude at any depth. Exact names and glob
# patterns are supported. A trailing "/" matches directories only.
# Examples: ".*" (hidden names), "*.tmp", ".*/" (hidden directories).
ignored_folders = [
  ".git",
  ".svn",
  ".hg",
  "node_modules",
  "__pycache__",
  ".DS_Store",
]

# File extensions whose contents are extracted (without a leading dot).
# Every non-ignored file stays searchable by filename/path even when this
# list is empty. Extensions without a built-in parser are read as plain text.
indexed_extensions = {indexed_extensions}

# Directory where the search index is stored.
index_directory = "{index_dir}"

# Maximum number of characters in a preview snippet.
max_preview_size = 200

# Context lines shown above and below each search match in previews.
# When the query is empty, the leading lines of the file are shown instead.
# Default: 3
preview_context_lines = 3

# Visual theme preference: light, dark, or system.
theme = "system"

# Commit the index every N documents during indexing.
# Set to 0 for a single commit at the end (legacy behavior).
# Default: 500
commit_interval = 500

# Automatically index enabled folders when the GUI starts.
# Default: true
index_on_startup = true

# Tolerate single-character typos in searches (fuzzy matching).
# When disabled, partial-word (starts-with) matching still works but
# only against exact index terms — no distance-1 neighbors.
# Default: true
fuzzy_search = true

# Left sidebar width in pixels as dragged by the user.
# Written when the divider is dragged; startup and window resize never
# touch it. 0 = derive from main_split_ratio (legacy).
# Default: 0
main_split_width = 0

[logging]
# Log level: "off", "error", "warn", "info", "debug", "trace"
# Default: "error" (silent for end users)
# Can be overridden by RUST_LOG environment variable or --verbose CLI flag.
level = "error"

# Automatically delete log files older than N days on startup.
# Default: 7
max_retention_days = 7

[indexing]
# Skip text extraction for files larger than N megabytes.
# The file is still indexed by path and filename (metadata-only).
# Default: 50
max_file_size_mb = 50

# Maximum time allowed to parse a single document in seconds.
# If parsing exceeds this, the file is indexed metadata-only.
# Default: 10
parser_timeout_secs = 10

# Extract safe descriptive EXIF metadata from images (dimensions, camera
# make/model, capture date, description, software). GPS coordinates and
# personal identifiers are never extracted. Disabled by default.
extract_image_metadata = false

[pagination]
# Default number of search results returned per page
default_page_size = 20

# Maximum allowable limit per page
max_page_size = 100
"#
    )
}

/// Generates a default configuration file at the given path.
///
/// If the file already exists, this is a no-op and returns `Ok(false)`.
/// If the file is created successfully, returns `Ok(true)`.
///
/// The generated config uses the platform-specific default index directory.
///
/// # Errors
///
/// Returns an error if the file cannot be written.
pub fn generate_default(path: &Path) -> Result<bool> {
    if path.exists() {
        return Ok(false);
    }

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    std::fs::write(path, default_config_content())?;
    Ok(true)
}

/// Checks whether a configuration file exists at the given path.
pub fn config_exists(path: &Path) -> bool {
    path.exists()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::config::{AppConfig, Theme};
    use crate::model::IndexedFolder;
    use std::path::PathBuf;

    fn temp_config_path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join("glintindex_test");
        std::fs::create_dir_all(&dir).ok();
        dir.join(format!("{name}.toml"))
    }

    #[test]
    fn load_missing_extensions_uses_builtin_defaults() {
        let path = temp_config_path("legacy_extensions");
        std::fs::write(
            &path,
            r#"indexed_folders = []
ignored_folders = []
index_directory = "/tmp/index"
theme = "system"
max_preview_size = 200
"#,
        )
        .unwrap();

        let config = load(&path).unwrap();
        assert_eq!(
            config.indexed_extensions,
            crate::config::builtin_extensions()
        );
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn load_normalizes_and_filters_extensions() {
        let path = temp_config_path("normalize_extensions");
        std::fs::write(
            &path,
            r#"indexed_folders = []
ignored_folders = []
index_directory = "/tmp/index"
theme = "system"
max_preview_size = 200
indexed_extensions = ["RS", ".md", "bad/ext", "rs"]
"#,
        )
        .unwrap();

        let config = load(&path).unwrap();
        assert_eq!(config.indexed_extensions, vec!["md", "rs"]);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn load_sanitizes_ignore_patterns() {
        let path = temp_config_path("ignore_patterns");
        std::fs::write(
            &path,
            r#"indexed_folders = []
ignored_folders = [" .* ", ".*", "*", "[bad", "*.tmp"]
index_directory = "/tmp/index"
theme = "system"
max_preview_size = 200
"#,
        )
        .unwrap();

        let config = load(&path).unwrap();
        assert_eq!(config.ignored_folders, vec![".*", "*.tmp"]);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn load_migrates_previous_default_extensions_to_include_doc() {
        let path = temp_config_path("migrate_extensions");
        let mut previous_defaults = crate::config::builtin_extensions();
        previous_defaults.retain(|ext| ext != "doc");
        let config = AppConfig {
            index_directory: PathBuf::from("/tmp/index"),
            indexed_extensions: previous_defaults,
            ..AppConfig::default()
        };
        save(&path, &config).unwrap();

        let loaded = load(&path).unwrap();
        assert_eq!(
            loaded.indexed_extensions,
            crate::config::builtin_extensions()
        );
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn load_does_not_add_doc_to_customized_extensions() {
        let path = temp_config_path("custom_extensions_no_doc");
        let mut custom = crate::config::builtin_extensions();
        custom.retain(|ext| ext != "doc" && ext != "md");
        let config = AppConfig {
            index_directory: PathBuf::from("/tmp/index"),
            indexed_extensions: custom.clone(),
            ..AppConfig::default()
        };
        save(&path, &config).unwrap();

        let loaded = load(&path).unwrap();
        assert_eq!(loaded.indexed_extensions, custom);
        assert!(!loaded.indexed_extensions.iter().any(|ext| ext == "doc"));
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn default_config_includes_indexed_extensions() {
        let content = default_config_content();
        assert!(content.contains("indexed_extensions = ["));
        assert!(content.contains("\"rs\""));
    }

    #[test]
    fn load_returns_default_when_file_missing() {
        let path = temp_config_path("nonexistent");
        let config = load(&path).unwrap();
        assert_eq!(config, AppConfig::default());
    }

    #[test]
    fn save_and_load_roundtrip() {
        let path = temp_config_path("roundtrip");
        let config = AppConfig {
            indexed_folders: vec![IndexedFolder::enabled(PathBuf::from("/test"))],
            index_directory: PathBuf::from("/tmp/test-index"),
            theme: Theme::Dark,
            max_preview_size: 500,
            ..Default::default()
        };

        save(&path, &config).unwrap();
        let loaded = load(&path).unwrap();

        assert_eq!(config, loaded);

        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn load_expands_tilde_in_index_directory() {
        let path = temp_config_path("tilde_expansion");
        let content = r#"
indexed_folders = []
ignored_folders = []
index_directory = "~/.local/share/glintindex/index"
max_preview_size = 200
theme = "system"
"#;
        std::fs::write(&path, content).unwrap();

        let config = load(&path).unwrap();
        assert!(!config.index_directory.to_string_lossy().starts_with('~'));
        assert!(config.index_directory.is_absolute());

        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn expand_tilde_noop_when_no_tilde() {
        let mut path = PathBuf::from("/absolute/path");
        expand_tilde(&mut path);
        assert_eq!(path, PathBuf::from("/absolute/path"));
    }

    #[test]
    fn expand_tilde_uses_dirs_fallback() {
        // Even if HOME is unset, dirs::home_dir() should provide a fallback
        let original = std::env::var("HOME");
        // SAFETY: test-only, single-threaded
        unsafe {
            std::env::remove_var("HOME");
        }

        let mut path = PathBuf::from("~/test");
        expand_tilde(&mut path);

        // Should have expanded (either via HOME or dirs::home_dir())
        assert!(!path.to_string_lossy().starts_with('~'));

        if let Ok(val) = original {
            // SAFETY: test-only, single-threaded
            unsafe {
                std::env::set_var("HOME", val);
            }
        }
    }

    #[test]
    fn default_config_content_contains_platform_path() {
        let content = default_config_content();
        let index_dir = default_index_directory_display();
        assert!(
            content.contains(&index_dir),
            "expected content to contain platform path '{index_dir}'"
        );
        assert!(!content.contains("~/"), "should not contain tilde path");
    }

    #[test]
    fn generate_default_creates_file_with_platform_path() {
        let path = temp_config_path("generate_platform");
        std::fs::remove_file(&path).ok();

        let created = generate_default(&path).unwrap();
        assert!(created);
        assert!(path.exists());

        let contents = std::fs::read_to_string(&path).unwrap();
        let index_dir = default_index_directory_display();
        assert!(contents.contains(&index_dir));

        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn save_creates_parent_directories() {
        let path = temp_config_path("deep/nested/config.toml");
        let config = AppConfig::default();

        save(&path, &config).unwrap();
        assert!(path.exists());

        std::fs::remove_dir_all(temp_config_path("deep")).ok();
    }

    #[test]
    fn load_invalid_toml_returns_error() {
        let path = temp_config_path("invalid");
        std::fs::write(&path, "this is not valid toml {{{{").unwrap();

        let result = load(&path);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("TOML parse error"));

        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn generate_default_creates_file() {
        let path = temp_config_path("generate_test");
        std::fs::remove_file(&path).ok();

        let created = generate_default(&path).unwrap();
        assert!(created);
        assert!(path.exists());

        let contents = std::fs::read_to_string(&path).unwrap();
        assert!(contents.contains("GlintIndex Configuration"));
        assert!(contents.contains("ignored_folders"));

        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn generate_default_noop_when_exists() {
        let path = temp_config_path("generate_noop");
        std::fs::write(&path, "existing content").unwrap();

        let created = generate_default(&path).unwrap();
        assert!(!created);

        let contents = std::fs::read_to_string(&path).unwrap();
        assert_eq!(contents, "existing content");

        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn config_exists_returns_correctly() {
        let path = temp_config_path("exists_test");
        assert!(!config_exists(&path));

        std::fs::write(&path, "").unwrap();
        assert!(config_exists(&path));

        std::fs::remove_file(&path).ok();
    }
}
