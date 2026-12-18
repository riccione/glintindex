use std::collections::HashSet;

/// Default directory names that should always be ignored during scanning.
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

/// Decides whether a path should be skipped during filesystem scanning.
///
/// Combines a set of default ignored directory names with optionally
/// provided custom ignore patterns. The check is purely logical —
/// no filesystem access is performed.
#[derive(Debug, Clone)]
pub struct IgnoreRules {
    ignored_dirs: HashSet<String>,
}

impl IgnoreRules {
    /// Creates `IgnoreRules` with the default ignored directories.
    pub fn new() -> Self {
        Self::with_custom(&[])
    }

    /// Creates `IgnoreRules` with the default directories plus custom names.
    ///
    /// Custom names are merged with the defaults, so passing a name that
    /// already exists in the defaults is harmless.
    pub fn with_custom(custom: &[String]) -> Self {
        let mut ignored_dirs: HashSet<String> =
            DEFAULT_IGNORED_DIRS.iter().map(|s| s.to_string()).collect();
        for name in custom {
            ignored_dirs.insert(name.clone());
        }
        Self { ignored_dirs }
    }

    /// Returns `true` if the given directory name should be skipped.
    pub fn should_ignore_dir(&self, name: &str) -> bool {
        self.ignored_dirs.contains(name)
    }
}

impl Default for IgnoreRules {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_rules_contain_common_dirs() {
        let rules = IgnoreRules::new();
        assert!(rules.should_ignore_dir(".git"));
        assert!(rules.should_ignore_dir("target"));
        assert!(rules.should_ignore_dir("node_modules"));
        assert!(rules.should_ignore_dir(".idea"));
        assert!(rules.should_ignore_dir(".vscode"));
        assert!(rules.should_ignore_dir(".cache"));
        assert!(rules.should_ignore_dir("dist"));
        assert!(rules.should_ignore_dir("build"));
    }

    #[test]
    fn default_rules_do_not_ignore_src() {
        let rules = IgnoreRules::new();
        assert!(!rules.should_ignore_dir("src"));
        assert!(!rules.should_ignore_dir("crates"));
    }

    #[test]
    fn custom_rules_merge() {
        let custom = vec!["my_custom_dir".to_string(), ".git".to_string()];
        let rules = IgnoreRules::with_custom(&custom);
        assert!(rules.should_ignore_dir("my_custom_dir"));
        assert!(rules.should_ignore_dir(".git"));
    }
}
