//! Extension normalization and file-format selection.

use std::collections::BTreeSet;
use std::path::Path;

use crate::error::{GlintIndexError, Result};
use crate::parser::ParserRegistry;

/// Maximum accepted extension length in bytes.
const MAX_EXTENSION_LEN: usize = 32;

/// Normalizes one user-supplied extension.
///
/// Leading dots and surrounding whitespace are stripped and the result is
/// lowercased. Extensions must be non-empty and contain only ASCII
/// alphanumerics, `_`, `-`, or `+`.
pub fn normalize_extension(raw: &str) -> Result<String> {
    let trimmed = raw.trim().trim_start_matches('.');
    if trimmed.is_empty() {
        return Err(GlintIndexError::InvalidInput(
            "extension cannot be empty".to_string(),
        ));
    }
    if trimmed.len() > MAX_EXTENSION_LEN {
        return Err(GlintIndexError::InvalidInput(format!(
            "extension '{raw}' is longer than {MAX_EXTENSION_LEN} characters"
        )));
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+'))
    {
        return Err(GlintIndexError::InvalidInput(format!(
            "invalid extension '{raw}': use only letters, digits, '_', '-', or '+'"
        )));
    }
    Ok(trimmed.to_ascii_lowercase())
}

/// Returns the built-in extensions supported by the compiled parsers.
pub fn builtin_extensions() -> Vec<String> {
    let registry = ParserRegistry::new();
    registry
        .supported_extensions()
        .into_iter()
        .filter_map(|ext| normalize_extension(ext).ok())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Normalizes a list, dropping invalid entries and duplicates.
///
/// Used for lenient loading of hand-edited configuration.
pub fn sanitize_extensions(raw: &[String]) -> Vec<String> {
    raw.iter()
        .filter_map(|ext| match normalize_extension(ext) {
            Ok(normalized) => Some(normalized),
            Err(err) => {
                tracing::warn!(
                    target: "glintindex::config",
                    extension = %ext,
                    error = %err,
                    "ignoring invalid file extension"
                );
                None
            }
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Normalized set of extensions accepted for indexing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionSelection {
    extensions: BTreeSet<String>,
}

impl ExtensionSelection {
    /// Builds a selection from raw extension strings.
    ///
    /// Fails if any supplied extension is invalid.
    pub fn new<I, S>(extensions: I) -> Result<Self>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut selection = Self {
            extensions: BTreeSet::new(),
        };
        for extension in extensions {
            selection.insert(extension.as_ref())?;
        }
        Ok(selection)
    }

    /// Uses the built-in extensions supported by the compiled parsers.
    pub fn builtin() -> Self {
        Self {
            extensions: builtin_extensions().into_iter().collect(),
        }
    }

    /// Builds a selection from a previously normalized list.
    pub(crate) fn from_normalized(extensions: impl IntoIterator<Item = String>) -> Self {
        Self {
            extensions: extensions.into_iter().collect(),
        }
    }

    /// Adds one extension, returning whether it was newly inserted.
    pub fn insert(&mut self, raw: &str) -> Result<bool> {
        let normalized = normalize_extension(raw)?;
        Ok(self.extensions.insert(normalized))
    }

    /// Removes one extension, returning whether it was present.
    pub fn remove(&mut self, raw: &str) -> Result<bool> {
        let normalized = normalize_extension(raw)?;
        Ok(self.extensions.remove(&normalized))
    }

    /// Returns whether an extension token (without a leading dot) is enabled.
    pub fn contains_extension(&self, extension: &str) -> bool {
        self.extensions.contains(&extension.to_ascii_lowercase())
    }

    /// Returns whether a path has an enabled extension.
    pub fn matches(&self, path: &Path) -> bool {
        path.extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| self.contains_extension(ext))
    }

    /// Returns the enabled extensions in sorted order.
    pub fn to_vec(&self) -> Vec<String> {
        self.extensions.iter().cloned().collect()
    }

    /// Returns the number of enabled extensions.
    pub fn len(&self) -> usize {
        self.extensions.len()
    }

    /// Returns whether no extensions are enabled.
    pub fn is_empty(&self) -> bool {
        self.extensions.is_empty()
    }
}

impl Default for ExtensionSelection {
    fn default() -> Self {
        Self::builtin()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_extension_input() {
        assert_eq!(normalize_extension("  .RS ").unwrap(), "rs");
        assert_eq!(normalize_extension("c++").unwrap(), "c++");
        assert!(normalize_extension("").is_err());
        assert!(normalize_extension("tar.gz").is_err());
        assert!(normalize_extension("../rs").is_err());
        assert!(normalize_extension("a/b").is_err());
    }

    #[test]
    fn selection_matches_case_insensitively() {
        let selection = ExtensionSelection::new(["RS", ".md", "rs"]).unwrap();
        assert_eq!(selection.to_vec(), vec!["md", "rs"]);
        assert!(selection.matches(Path::new("src/main.RS")));
        assert!(selection.matches(Path::new("README.md")));
        assert!(!selection.matches(Path::new("image.png")));
        assert!(!selection.matches(Path::new("Makefile")));
    }

    #[test]
    fn builtin_extensions_cover_parsers_and_text() {
        let builtin = builtin_extensions();
        assert!(builtin.contains(&"rs".to_string()));
        assert!(builtin.contains(&"txt".to_string()));
        assert!(builtin.contains(&"pdf".to_string()));
        assert!(builtin.contains(&"doc".to_string()));
        assert!(builtin.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn sanitize_drops_invalid_and_duplicates() {
        let raw = vec![
            "TXT".to_string(),
            ".txt".to_string(),
            "bad/ext".to_string(),
            "md".to_string(),
        ];
        assert_eq!(sanitize_extensions(&raw), vec!["md", "txt"]);
    }
}
