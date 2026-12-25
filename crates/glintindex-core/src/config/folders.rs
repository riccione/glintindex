//! Configured-folder containment and effective scan roots.
//!
//! Enabled folders must not be nested: a child nested under an enabled
//! parent would otherwise be scanned and watched twice. Disabled entries
//! may still overlap and become active when the covering parent is
//! disabled.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::model::IndexedFolder;

/// Returns whether `child` is strictly inside `ancestor`.
///
/// Uses component-aware path containment, so `/foo/bar` does not contain
/// `/foo/bar2`.
pub fn contains_path(ancestor: &Path, child: &Path) -> bool {
    ancestor != child && child.starts_with(ancestor)
}

fn normalized_path(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// Returns enabled folders that are not nested inside another enabled folder.
///
/// This is the effective scan/watch set. Disabled folders never cover
/// anything, and duplicate legacy entries are collapsed in config order.
pub fn effective_enabled_folders(folders: &[IndexedFolder]) -> Vec<PathBuf> {
    let enabled: Vec<PathBuf> = folders
        .iter()
        .filter(|folder| folder.enabled)
        .map(|folder| normalized_path(&folder.path))
        .collect();

    let mut seen = HashSet::new();
    let mut effective = Vec::new();
    for path in &enabled {
        if !seen.insert(path.clone()) {
            continue;
        }
        if enabled.iter().any(|other| contains_path(other, path)) {
            continue;
        }
        effective.push(path.clone());
    }
    effective
}

/// Finds an enabled configured folder that strictly contains `candidate`.
pub fn enabled_ancestor(folders: &[IndexedFolder], candidate: &Path) -> Option<PathBuf> {
    let candidate = normalized_path(candidate);
    folders
        .iter()
        .filter(|folder| folder.enabled)
        .map(|folder| normalized_path(&folder.path))
        .find(|path| contains_path(path, &candidate))
}

/// Returns enabled configured folders strictly contained by `candidate`.
pub fn enabled_descendants(folders: &[IndexedFolder], candidate: &Path) -> Vec<PathBuf> {
    let candidate = normalized_path(candidate);
    folders
        .iter()
        .filter(|folder| folder.enabled)
        .map(|folder| normalized_path(&folder.path))
        .filter(|path| contains_path(&candidate, path))
        .collect()
}

/// Validates that enabling `candidate` would not overlap another enabled root.
///
/// Exact duplicates are handled separately by configuration mutations.
pub fn validate_enabled_overlap(folders: &[IndexedFolder], candidate: &Path) -> Result<(), String> {
    if let Some(ancestor) = enabled_ancestor(folders, candidate) {
        return Err(format!(
            "folder is already covered by: {}",
            ancestor.display()
        ));
    }

    let descendants = enabled_descendants(folders, candidate);
    if !descendants.is_empty() {
        let listed = descendants
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!(
            "folder contains already enabled folder(s): {listed}"
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn containment_is_component_aware() {
        assert!(contains_path(Path::new("/a/b"), Path::new("/a/b/c")));
        assert!(!contains_path(Path::new("/a/b"), Path::new("/a/bc")));
        assert!(!contains_path(Path::new("/a/b"), Path::new("/a/b")));
    }

    #[test]
    fn effective_roots_skip_children_under_enabled_parent() {
        let folders = vec![
            IndexedFolder::enabled(PathBuf::from("/a/b/c")),
            IndexedFolder::enabled(PathBuf::from("/a/b")),
            IndexedFolder::enabled(PathBuf::from("/x/y")),
        ];
        let effective = effective_enabled_folders(&folders);
        assert_eq!(
            effective,
            vec![PathBuf::from("/a/b"), PathBuf::from("/x/y")]
        );
    }

    #[test]
    fn disabled_parent_does_not_cover_enabled_child() {
        let folders = vec![
            IndexedFolder::disabled(PathBuf::from("/a/b")),
            IndexedFolder::enabled(PathBuf::from("/a/b/c")),
        ];
        let effective = effective_enabled_folders(&folders);
        assert_eq!(effective, vec![PathBuf::from("/a/b/c")]);
    }

    #[test]
    fn validation_rejects_covered_child_and_parent_conflicts() {
        let folders = vec![
            IndexedFolder::enabled(PathBuf::from("/a/b")),
            IndexedFolder::enabled(PathBuf::from("/a/b/c")),
        ];
        assert!(validate_enabled_overlap(&folders, Path::new("/a/b/c/d")).is_err());
        assert!(validate_enabled_overlap(&folders, Path::new("/a")).is_err());
        assert!(validate_enabled_overlap(&folders, Path::new("/other")).is_ok());
    }
}
