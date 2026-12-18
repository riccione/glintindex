//! Wildcard-based ignore rules for files and directories.

use std::collections::HashSet;

use globset::{GlobBuilder, GlobMatcher};

use crate::error::{GlintIndexError, Result};

/// Directory names ignored by default in addition to configured entries.
const DEFAULT_IGNORED_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    ".idea",
    ".vscode",
    ".cache",
    "dist",
    "build",
];

/// Representative names used to reject catch-all patterns.
const UNIVERSAL_PROBES: &[&str] = &[
    "file.txt",
    "folder",
    "README",
    "src",
    ".env",
    "UPPERCASE",
    "123",
    "a-b_c",
];

#[derive(Clone)]
struct IgnoreRule {
    matcher: GlobMatcher,
    dir_only: bool,
}

/// Compiled ignore patterns matched against file or directory names.
#[derive(Clone)]
pub struct IgnoreMatcher {
    rules: Vec<IgnoreRule>,
}

impl IgnoreMatcher {
    /// Compiles patterns leniently, logging and skipping malformed entries.
    pub fn new(patterns: &[String]) -> Self {
        let mut rules = Vec::new();
        for pattern in patterns {
            match compile_rule(pattern) {
                Ok(rule) => rules.push(rule),
                Err(err) => {
                    tracing::warn!(
                        target: "glintindex::ignore",
                        pattern = %pattern,
                        error = %err,
                        "ignoring invalid ignore pattern"
                    );
                }
            }
        }
        Self { rules }
    }

    /// Builds the built-in defaults merged with configured patterns.
    pub fn with_defaults(custom: &[String]) -> Self {
        let mut patterns: Vec<String> = DEFAULT_IGNORED_DIRS
            .iter()
            .map(|name| (*name).to_string())
            .collect();
        patterns.extend(custom.iter().cloned());
        Self::new(&patterns)
    }

    /// Returns whether `name` should be ignored.
    ///
    /// Directory-only patterns (those ending in `/`) match only when
    /// `is_dir` is true; all other patterns match both files and directories.
    pub fn should_ignore_name(&self, name: &str, is_dir: bool) -> bool {
        self.rules
            .iter()
            .any(|rule| (!rule.dir_only || is_dir) && rule.matcher.is_match(name))
    }
}

impl Default for IgnoreMatcher {
    fn default() -> Self {
        Self::with_defaults(&[])
    }
}

fn compile_rule(raw: &str) -> Result<IgnoreRule> {
    let pattern = raw.trim();
    if pattern.is_empty() {
        return Err(GlintIndexError::InvalidInput(
            "ignore pattern cannot be empty".to_string(),
        ));
    }

    let (body, dir_only) = match pattern.strip_suffix('/') {
        Some(body) => (body, true),
        None => (pattern, false),
    };
    if body.is_empty() {
        return Err(GlintIndexError::InvalidInput(format!(
            "invalid ignore pattern '{pattern}': empty directory pattern"
        )));
    }
    if body.contains('/') {
        return Err(GlintIndexError::InvalidInput(format!(
            "invalid ignore pattern '{pattern}': match names only; '/' is only allowed at the end"
        )));
    }

    let glob = GlobBuilder::new(body)
        .literal_separator(true)
        .build()
        .map_err(|err| {
            GlintIndexError::InvalidInput(format!("invalid ignore pattern '{pattern}': {err}"))
        })?;
    let matcher = glob.compile_matcher();
    if UNIVERSAL_PROBES.iter().all(|probe| matcher.is_match(probe)) {
        return Err(GlintIndexError::InvalidInput(format!(
            "ignore pattern '{pattern}' matches every file and directory"
        )));
    }

    Ok(IgnoreRule { matcher, dir_only })
}

/// Validates a pattern and returns its trimmed form.
pub fn validate_ignore_pattern(raw: &str) -> Result<String> {
    compile_rule(raw)?;
    Ok(raw.trim().to_string())
}

/// Validates configured patterns, dropping malformed or duplicate entries.
pub fn sanitize_ignore_patterns(raw: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut sanitized = Vec::new();
    for pattern in raw {
        match validate_ignore_pattern(pattern) {
            Ok(normalized) if seen.insert(normalized.clone()) => sanitized.push(normalized),
            Ok(_) => {}
            Err(err) => {
                tracing::warn!(
                    target: "glintindex::ignore",
                    pattern = %pattern,
                    error = %err,
                    "dropping invalid ignore pattern from configuration"
                );
            }
        }
    }
    sanitized
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ignore(patterns: &[&str]) -> IgnoreMatcher {
        IgnoreMatcher::new(
            &patterns
                .iter()
                .map(|pattern| (*pattern).to_string())
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn exact_and_default_names_match() {
        let matcher = IgnoreMatcher::with_defaults(&["node_modules".to_string()]);
        assert!(matcher.should_ignore_name(".git", true));
        assert!(matcher.should_ignore_name("target", true));
        assert!(matcher.should_ignore_name("node_modules", true));
        assert!(!matcher.should_ignore_name("src", true));
    }

    #[test]
    fn glob_patterns_match_names() {
        let matcher = ignore(&[".*", "*.tmp", "cache?"]);
        assert!(matcher.should_ignore_name(".git", true));
        assert!(matcher.should_ignore_name(".env", false));
        assert!(matcher.should_ignore_name("notes.tmp", false));
        assert!(matcher.should_ignore_name("cache1", true));
        assert!(!matcher.should_ignore_name("cache12", true));
        assert!(!matcher.should_ignore_name("visible", false));
    }

    #[test]
    fn character_classes_are_supported() {
        let matcher = ignore(&["[._]*"]);
        assert!(matcher.should_ignore_name(".cache", true));
        assert!(matcher.should_ignore_name("_build", true));
        assert!(!matcher.should_ignore_name("src", true));
    }

    #[test]
    fn trailing_slash_matches_directories_only() {
        let matcher = ignore(&[".*/"]);
        assert!(matcher.should_ignore_name(".git", true));
        assert!(!matcher.should_ignore_name(".env", false));
    }

    #[test]
    fn rejects_invalid_and_universal_patterns() {
        assert!(validate_ignore_pattern("").is_err());
        assert!(validate_ignore_pattern("/").is_err());
        assert!(validate_ignore_pattern("[unterminated").is_err());
        assert!(validate_ignore_pattern("foo/bar").is_err());
        assert!(validate_ignore_pattern("*").is_err());
        assert!(validate_ignore_pattern("*.*").is_ok());
        assert!(validate_ignore_pattern(".*").is_ok());
        assert!(validate_ignore_pattern(".*/").is_ok());
    }

    #[test]
    fn sanitize_drops_invalid_and_duplicates() {
        let raw = vec![
            " .* ".to_string(),
            ".*".to_string(),
            "*".to_string(),
            "*.tmp".to_string(),
        ];
        assert_eq!(sanitize_ignore_patterns(&raw), vec![".*", "*.tmp"]);
    }
}
