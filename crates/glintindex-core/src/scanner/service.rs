use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use walkdir::WalkDir;

use crate::config::{ExtensionSelection, IgnoreMatcher};
use crate::error::Result;
use crate::index::{
    CONTENT_STATE_INDEXED, CONTENT_STATE_METADATA_ONLY, CONTENT_STATE_UNAVAILABLE, IndexService,
};
use crate::model::Document;
use crate::parser::ParserRegistry;
use crate::parser::trait_impl::DocumentParser;
use crate::traits::DocumentIndexer;

use super::parser;
use super::progress::{NoopReporter, ProgressReporter};
use super::statistics::ScannerStatistics;

/// High-level filesystem scanner that discovers, parses, and indexes files.
///
/// `FilesystemScanner` coordinates the entire scan pipeline: walking
/// directories, applying ignore rules, filtering by file type, reading
/// content, and sending results to the [`IndexService`]. It hides all
/// `walkdir` types from the public API.
///
/// # Progress Reporting
///
/// The scanner accepts an optional [`ProgressReporter`] via
/// [`with_progress`](Self::with_progress). When provided, the scanner
/// calls the reporter during file processing, allowing frontends to
/// display real-time progress without duplicating scan logic.
///
/// # Examples
///
/// ```no_run
/// use glintindex_core::scanner::FilesystemScanner;
/// use glintindex_core::index::IndexService;
/// use std::path::Path;
///
/// let index_service = IndexService::open_or_create(Path::new("/tmp/index")).unwrap();
/// let scanner = FilesystemScanner::new(&index_service);
/// let stats = scanner.scan_directory(Path::new("/home/user/docs")).unwrap();
/// println!("Indexed {} files", stats.files_indexed);
/// ```
pub struct FilesystemScanner<'a> {
    index_service: &'a IndexService,
    ignore_rules: IgnoreMatcher,
    extensions: ExtensionSelection,
    parser_registry: ParserRegistry,
    reporter: &'a dyn ProgressReporter,
    commit_interval: usize,
    max_file_size_bytes: u64,
    parser_timeout_secs: u64,
    extract_image_metadata: bool,
}

impl<'a> FilesystemScanner<'a> {
    /// Creates a new scanner with default ignore rules and no progress reporting.
    pub fn new(index_service: &'a IndexService) -> Self {
        Self {
            index_service,
            ignore_rules: IgnoreMatcher::with_defaults(&[]),
            extensions: ExtensionSelection::builtin(),
            parser_registry: ParserRegistry::new(),
            reporter: &NoopReporter,
            commit_interval: 0,
            max_file_size_bytes: 50 * 1024 * 1024,
            parser_timeout_secs: 10,
            extract_image_metadata: false,
        }
    }

    /// Creates a new scanner with custom ignore patterns merged into the defaults.
    pub fn with_custom_ignores(index_service: &'a IndexService, custom: &[String]) -> Self {
        Self {
            index_service,
            ignore_rules: IgnoreMatcher::with_defaults(custom),
            extensions: ExtensionSelection::builtin(),
            parser_registry: ParserRegistry::new(),
            reporter: &NoopReporter,
            commit_interval: 0,
            max_file_size_bytes: 50 * 1024 * 1024,
            parser_timeout_secs: 10,
            extract_image_metadata: false,
        }
    }

    /// Sets a progress reporter for scanning operations.
    ///
    /// The reporter is called during file discovery, indexing, and
    /// error handling to provide real-time progress feedback.
    pub fn with_progress(mut self, reporter: &'a dyn ProgressReporter) -> Self {
        self.reporter = reporter;
        self
    }

    /// Sets the commit interval for incremental commits.
    ///
    /// When set to a value greater than 0, the scanner will commit the
    /// index every N successfully indexed documents. Set to 0 to disable
    /// incremental commits (single commit at end of scan).
    pub fn with_commit_interval(mut self, interval: usize) -> Self {
        self.commit_interval = interval;
        self
    }

    /// Restricts indexing to the configured file extensions.
    ///
    /// An empty list disables all extension-based file discovery.
    pub fn with_extensions(mut self, extensions: &[String]) -> Self {
        self.extensions =
            ExtensionSelection::from_normalized(crate::config::sanitize_extensions(extensions));
        self
    }

    /// Enables or disables extraction of safe EXIF fields from images.
    pub fn with_image_metadata(mut self, enabled: bool) -> Self {
        self.extract_image_metadata = enabled;
        self
    }

    /// Sets the maximum file size in bytes.
    ///
    /// Files larger than this are indexed by metadata only (path/filename)
    /// without reading the full content into memory.
    pub fn with_max_file_size(mut self, bytes: u64) -> Self {
        self.max_file_size_bytes = bytes;
        self
    }

    /// Sets the parser timeout in seconds.
    ///
    /// If parsing a file exceeds this duration, the file is indexed
    /// metadata-only and processing continues to the next file.
    pub fn with_parser_timeout(mut self, secs: u64) -> Self {
        self.parser_timeout_secs = secs;
        self
    }

    /// Scans a single directory recursively and indexes all supported files.
    ///
    /// Returns [`ScannerStatistics`] summarizing what was found and processed.
    /// Errors on individual files are recovered from — one bad file does not
    /// stop the scan.
    ///
    /// After the walk, index entries for tracked files that no longer exist
    /// under the scanned directory are removed (deleted-file reconciliation).
    /// Reconciliation is skipped if the root directory cannot be read, so a
    /// transient I/O failure never wipes the index.
    ///
    /// # Errors
    ///
    /// Returns an error only if the root directory cannot be read.
    pub fn scan_directory(&self, directory: &Path) -> Result<ScannerStatistics> {
        let mut stats = ScannerStatistics::new();
        let mut docs_since_commit = 0usize;
        let mut seen_paths: HashSet<String> = HashSet::new();
        let ignore_rules = self.ignore_rules.clone();
        let scan_root = directory.to_path_buf();

        self.reporter
            .on_operation_started("Scanning directories...");

        let walker = WalkDir::new(directory)
            .follow_links(true)
            .into_iter()
            .filter_entry(move |entry| {
                // Explicitly configured roots are always scanned even if
                // their own name matches a hidden/broad ignore pattern.
                if entry.path() == scan_root {
                    return true;
                }
                let Some(name) = entry.file_name().to_str() else {
                    return true;
                };
                !ignore_rules.should_ignore_name(name, entry.file_type().is_dir())
            });

        for entry in walker {
            let entry = match entry {
                Ok(e) => e,
                Err(err) => {
                    tracing::debug!(
                        target: "glintindex::scanner",
                        error = %err,
                        "directory walk error"
                    );
                    continue;
                }
            };

            if entry.file_type().is_dir() {
                stats.inc_directories_scanned();
                continue;
            }

            // File entry
            let path = entry.path();
            stats.inc_files_discovered();
            self.reporter.on_file_discovered(path);

            // Every non-ignored file is recorded, even when only its
            // filename/path will be indexed. Record presence before
            // parse/read failures so existing files are not treated as
            // deleted.
            seen_paths.insert(path.to_string_lossy().into_owned());

            // Check metadata to determine if file needs processing
            let path_str = path.to_string_lossy();
            let file_meta = std::fs::metadata(path);
            let current_size = file_meta.as_ref().map(|m| m.len() as i64).unwrap_or(0);
            let current_modified = file_meta
                .as_ref()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);

            let wants_content = self.wants_content(path);

            // Query metadata repository to check if file has changed or
            // its content-policy state no longer matches the current config.
            let is_new_file = if let Some(repo) = self.index_service.metadata() {
                if let Ok(guard) = repo.lock() {
                    match guard.get(&path_str) {
                        Ok(Some(existing)) => {
                            let stored_requests_content = existing.parser_version != 0;
                            if existing.size == current_size
                                && existing.modified == current_modified
                                && stored_requests_content == wants_content
                            {
                                stats.inc_files_unchanged();
                                self.reporter.on_file_skipped(path);
                                continue;
                            }
                            false
                        }
                        Ok(None) => true, // No metadata — new file
                        Err(_) => true,   // Query error — process anyway
                    }
                } else {
                    true // Lock poisoned — process anyway
                }
            } else {
                true // No metadata repository — process anyway
            };

            match self.process_file(path) {
                Ok(doc) => {
                    let content_state = if !wants_content {
                        CONTENT_STATE_METADATA_ONLY
                    } else if doc.is_metadata_only {
                        CONTENT_STATE_UNAVAILABLE
                    } else {
                        CONTENT_STATE_INDEXED
                    };
                    if let Err(err) = self
                        .index_service
                        .update_document_with_content_state(&doc, content_state)
                    {
                        let file_size = doc.size;
                        let extension = doc
                            .path
                            .extension()
                            .and_then(|e| e.to_str())
                            .unwrap_or("unknown")
                            .to_string();

                        tracing::debug!(
                            target: "glintindex::scanner",
                            operation = "index",
                            path = %doc.path.display(),
                            extension = %extension,
                            size = file_size,
                            error = %err,
                            "failed to update document in index"
                        );
                        stats.inc_files_failed();
                        self.reporter.on_file_failed(path, &err.to_string());
                    } else {
                        tracing::debug!(
                            target: "glintindex::scanner",
                            operation = "index",
                            path = %path.display(),
                            metadata_only = doc.is_metadata_only,
                            "file indexed successfully"
                        );
                        if is_new_file {
                            stats.inc_files_indexed();
                        } else {
                            stats.inc_files_reindexed();
                        }
                        self.reporter.on_file_indexed(path);

                        // Track uncommitted documents for final commit
                        docs_since_commit += 1;

                        // Incremental commit when interval is reached
                        if self.commit_interval > 0 && docs_since_commit >= self.commit_interval {
                            self.index_service.flush_metadata_buffer()?;
                            self.index_service.commit()?;
                            docs_since_commit = 0;
                            stats.inc_commits();
                        }
                    }
                }
                Err(err) => {
                    tracing::debug!(
                        target: "glintindex::scanner",
                        operation = "index",
                        path = %path.display(),
                        error = %err,
                        "failed to process file"
                    );
                    stats.inc_files_failed();
                    self.reporter.on_file_failed(path, &err.to_string());
                }
            }
        }

        // Final flush of remaining buffered metadata and commit
        self.index_service.flush_metadata_buffer()?;
        if docs_since_commit > 0 {
            self.index_service.commit()?;
            stats.inc_commits();
        }

        // Remove index entries for tracked files that no longer exist
        let removed = self.reconcile_deletions(directory, &seen_paths, &mut stats);
        if removed > 0 {
            self.index_service.commit()?;
            stats.inc_commits();
        }

        self.reporter.on_operation_completed();
        Ok(stats)
    }

    /// Scans multiple directories and returns combined statistics.
    pub fn scan_directories(&self, directories: &[PathBuf]) -> Result<ScannerStatistics> {
        let mut combined = ScannerStatistics::new();
        for dir in directories {
            let stats = self.scan_directory(dir)?;
            combined.merge(&stats);
        }
        Ok(combined)
    }

    /// Removes index and metadata entries for tracked files under `root`
    /// that were not seen during the scan.
    ///
    /// Returns the number of documents removed. Reconciliation is skipped
    /// entirely when the root directory is not readable, so a transient
    /// I/O failure (e.g. unmounted drive) never wipes the index.
    fn reconcile_deletions(
        &self,
        root: &Path,
        seen_paths: &HashSet<String>,
        stats: &mut ScannerStatistics,
    ) -> u64 {
        if !root.is_dir() {
            tracing::warn!(
                target: "glintindex::scanner",
                path = %root.display(),
                "root directory not readable, skipping deleted-file reconciliation"
            );
            return 0;
        }

        let Some(repo) = self.index_service.metadata() else {
            return 0;
        };

        // Collect missing paths first — `remove_document` locks the same
        // repository, so the guard must be dropped before deleting.
        let missing: Vec<String> = match repo.lock() {
            Ok(guard) => match guard.list_paths_under(root) {
                Ok(paths) => paths
                    .into_iter()
                    .filter(|p| !seen_paths.contains(p.as_str()))
                    .collect(),
                Err(err) => {
                    tracing::debug!(
                        target: "glintindex::scanner",
                        error = %err,
                        "failed to list tracked paths, skipping reconciliation"
                    );
                    return 0;
                }
            },
            Err(_) => return 0,
        };

        let mut removed = 0u64;
        for path_str in missing {
            let path = Path::new(&path_str);
            if let Err(err) = self.index_service.remove_document(path) {
                tracing::debug!(
                    target: "glintindex::scanner",
                    path = %path.display(),
                    error = %err,
                    "failed to remove deleted document from index"
                );
                continue;
            }
            tracing::debug!(
                target: "glintindex::scanner",
                path = %path.display(),
                "removed deleted file from index"
            );
            removed += 1;
            stats.inc_files_removed();
            self.reporter.on_file_removed(path);
        }
        removed
    }

    fn wants_content(&self, path: &Path) -> bool {
        wants_content(path, &self.extensions, self.extract_image_metadata)
    }

    fn process_file(&self, path: &Path) -> Result<Document> {
        extract_document(
            path,
            &self.parser_registry,
            &self.extensions,
            self.extract_image_metadata,
            self.max_file_size_bytes,
        )
    }
}

/// Returns whether content extraction should be attempted for a path.
pub(crate) fn wants_content(
    path: &Path,
    extensions: &ExtensionSelection,
    extract_image_metadata: bool,
) -> bool {
    extensions.matches(path)
        || (extract_image_metadata && crate::image_metadata::is_supported_path(path))
}

/// Extracts searchable content for a path according to the current policy.
///
/// Files that are not selected for content extraction are returned as
/// metadata-only documents without reading their bytes.
pub(crate) fn extract_document(
    path: &Path,
    parser_registry: &ParserRegistry,
    extensions: &ExtensionSelection,
    extract_image_metadata: bool,
    max_file_size_bytes: u64,
) -> Result<Document> {
    let metadata = std::fs::metadata(path)?;
    let file_size = metadata.len();
    let modified = metadata.modified().unwrap_or(UNIX_EPOCH);

    let is_image_metadata =
        extract_image_metadata && crate::image_metadata::is_supported_path(path);
    if !extensions.matches(path) && !is_image_metadata {
        return Ok(Document::metadata_only(
            path.to_path_buf(),
            file_size,
            modified,
        ));
    }

    if file_size > max_file_size_bytes {
        tracing::debug!(
            target: "glintindex::scanner",
            path = %path.display(),
            size = file_size,
            max = max_file_size_bytes,
            "file exceeds size limit, indexing metadata only"
        );
        return Ok(Document::metadata_only(
            path.to_path_buf(),
            file_size,
            modified,
        ));
    }

    let bytes = std::fs::read(path)?;

    if is_image_metadata {
        let extracted = catch_unwind(AssertUnwindSafe(|| {
            crate::image_metadata::extract_text(&bytes, path)
        }));
        return Ok(match extracted {
            Ok(Some(text)) => Document::new(path.to_path_buf(), file_size, modified, text),
            _ => Document::metadata_only(path.to_path_buf(), file_size, modified),
        });
    }

    let is_binary_format = parser_registry.parser_for(path).supported_extensions()
        != crate::parser::PlainTextParser::new().supported_extensions();
    if !is_binary_format && parser::is_likely_binary(&bytes) {
        return Ok(Document::metadata_only(
            path.to_path_buf(),
            file_size,
            modified,
        ));
    }

    let parser = parser_registry.parser_for(path);
    let parser_name = parser_type_name(path);
    let result = catch_unwind(AssertUnwindSafe(|| parser.parse(&bytes, path)));

    match result {
        Ok(Ok(parse_result)) => Ok(Document::new(
            path.to_path_buf(),
            file_size,
            modified,
            parse_result.content,
        )),
        Ok(Err(err)) => {
            tracing::debug!(
                target: "glintindex::scanner",
                parser = %parser_name,
                path = %path.display(),
                error = %err,
                "parser error, indexing metadata only"
            );
            Ok(Document::metadata_only(
                path.to_path_buf(),
                file_size,
                modified,
            ))
        }
        Err(_panic) => {
            tracing::warn!(
                target: "glintindex::scanner",
                parser = %parser_name,
                path = %path.display(),
                "parser panicked, indexing metadata only"
            );
            Ok(Document::metadata_only(
                path.to_path_buf(),
                file_size,
                modified,
            ))
        }
    }
}

/// Returns a human-readable parser name for logging based on file extension.
fn parser_type_name(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "pdf" => "PDF",
        "doc" => "DOC",
        "docx" | "docm" => "DOCX",
        "xlsx" | "xlsm" | "xlsb" | "xls" => "XLSX",
        "pptx" | "pptm" => "PPTX",
        "rtf" => "RTF",
        "odt" => "ODT",
        _ => "text",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::IndexService;
    use std::fs;
    use tempfile::TempDir;

    fn setup_test_dir() -> (TempDir, PathBuf) {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("scan");
        fs::create_dir(&root).unwrap();
        (tmp, root)
    }

    fn create_index_service(tmp: &TempDir) -> IndexService {
        let index_path = tmp.path().join("index");
        IndexService::open_or_create(&index_path).unwrap()
    }

    #[test]
    fn scan_empty_directory() {
        let (tmp, root) = setup_test_dir();
        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        let stats = scanner.scan_directory(&root).unwrap();
        assert_eq!(stats.files_indexed, 0);
        assert_eq!(stats.files_discovered, 0);
    }

    #[test]
    fn scan_txt_file() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("hello.txt"), "hello world").unwrap();
        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        let stats = scanner.scan_directory(&root).unwrap();
        assert_eq!(stats.files_indexed, 1);
        assert_eq!(stats.files_discovered, 1);
    }

    #[test]
    fn scan_nested_directories() {
        let (tmp, root) = setup_test_dir();
        fs::create_dir_all(root.join("sub/nested")).unwrap();
        fs::write(root.join("a.txt"), "file a").unwrap();
        fs::write(root.join("sub/b.txt"), "file b").unwrap();
        fs::write(root.join("sub/nested/c.txt"), "file c").unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        let stats = scanner.scan_directory(&root).unwrap();
        assert_eq!(stats.files_indexed, 3);
        assert!(stats.directories_scanned >= 2);
    }

    #[test]
    fn skip_ignored_directories() {
        let (tmp, root) = setup_test_dir();
        fs::create_dir_all(root.join(".git/objects")).unwrap();
        fs::write(root.join("good.txt"), "content").unwrap();
        fs::write(root.join(".git/objects/abc"), "git object").unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        let stats = scanner.scan_directory(&root).unwrap();
        assert_eq!(stats.files_indexed, 1);
    }

    #[test]
    fn skip_target_directory() {
        let (tmp, root) = setup_test_dir();
        fs::create_dir_all(root.join("target/debug")).unwrap();
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
        fs::write(root.join("target/debug/binary"), "binary").unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        let stats = scanner.scan_directory(&root).unwrap();
        assert_eq!(stats.files_indexed, 1);
    }

    #[test]
    fn unselected_types_are_indexed_by_filename() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("image.png"), [0x89, 0x50, 0x4E, 0x47]).unwrap();
        fs::write(root.join("readme.txt"), "hello").unwrap();

        let service = create_index_service(&tmp);
        let stats = FilesystemScanner::new(&service)
            .scan_directory(&root)
            .unwrap();
        assert_eq!(stats.files_indexed, 2);
        assert_eq!(stats.files_skipped, 0);
    }

    #[test]
    fn scan_respects_configured_extensions() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("keep.TXT"), "keep me").unwrap();
        fs::write(root.join("custom.foo"), "custom text").unwrap();
        fs::write(root.join("skip.rs"), "fn skip() {}").unwrap();

        let service = create_index_service(&tmp);
        let extensions = vec!["txt".to_string(), ".FOO".to_string()];
        let scanner = FilesystemScanner::new(&service).with_extensions(&extensions);
        let stats = scanner.scan_directory(&root).unwrap();

        assert_eq!(stats.files_indexed, 3);
        assert_eq!(stats.files_discovered, 3);
    }

    #[test]
    fn removing_content_format_downgrades_to_metadata_only() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("keep.txt"), "keep").unwrap();
        fs::write(root.join("drop.rs"), "fn drop_me() {}").unwrap();

        let service = create_index_service(&tmp);
        let initial = FilesystemScanner::new(&service)
            .scan_directory(&root)
            .unwrap();
        assert_eq!(initial.files_indexed, 2);

        let scanner = FilesystemScanner::new(&service).with_extensions(&["txt".to_string()]);
        let second = scanner.scan_directory(&root).unwrap();
        assert_eq!(second.files_reindexed, 1);
        assert_eq!(second.files_removed, 0);

        use crate::traits::SearchEngine;
        let content = service.search(&crate::SearchQuery::new("drop_me")).unwrap();
        assert!(content.is_empty(), "removed format content must disappear");
        let by_name = service.search(&crate::SearchQuery::new("drop")).unwrap();
        assert_eq!(by_name.total, 1, "filename search must remain");
    }

    #[test]
    fn empty_extension_selection_indexes_by_filename_only() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("file.txt"), "content").unwrap();

        let service = create_index_service(&tmp);
        let stats = FilesystemScanner::new(&service)
            .with_extensions(&[])
            .scan_directory(&root)
            .unwrap();
        assert_eq!(stats.files_indexed, 1);
        assert_eq!(stats.files_skipped, 0);

        use crate::traits::SearchEngine;
        assert!(
            service
                .search(&crate::SearchQuery::new("content"))
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            service
                .search(&crate::SearchQuery::new("file"))
                .unwrap()
                .total,
            1
        );
    }

    #[test]
    fn all_files_are_searchable_by_name_without_reading_unselected_content() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("photo.jpg"), b"not really an image").unwrap();
        fs::write(root.join("passport.exe"), b"MZ binary payload").unwrap();
        fs::write(root.join("MakeFile"), "unique_private_text").unwrap();

        let service = create_index_service(&tmp);
        let stats = FilesystemScanner::new(&service)
            .scan_directory(&root)
            .unwrap();
        assert_eq!(stats.files_indexed, 3);

        use crate::traits::SearchEngine;
        assert_eq!(
            service
                .search(&crate::SearchQuery::new("passport"))
                .unwrap()
                .total,
            1
        );
        assert_eq!(
            service
                .search(&crate::SearchQuery::new("photo"))
                .unwrap()
                .total,
            1
        );
        assert!(
            service
                .search(&crate::SearchQuery::new("unique_private_text"))
                .unwrap()
                .is_empty(),
            "unselected file contents must not be indexed"
        );
    }

    #[test]
    fn enabling_content_format_reindexes_unchanged_file() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("code.rs"), "fn hidden_function_name() {}").unwrap();
        let service = create_index_service(&tmp);
        let txt = vec!["txt".to_string()];
        let initial = FilesystemScanner::new(&service)
            .with_extensions(&txt)
            .scan_directory(&root)
            .unwrap();
        assert_eq!(initial.files_indexed, 1);

        use crate::traits::SearchEngine;
        assert!(
            service
                .search(&crate::SearchQuery::new("hidden_function_name"))
                .unwrap()
                .is_empty()
        );

        let both = vec!["txt".to_string(), "rs".to_string()];
        let second = FilesystemScanner::new(&service)
            .with_extensions(&both)
            .scan_directory(&root)
            .unwrap();
        assert_eq!(second.files_reindexed, 1);
        assert_eq!(
            service
                .search(&crate::SearchQuery::new("hidden_function_name"))
                .unwrap()
                .total,
            1
        );
    }

    #[cfg(feature = "image-metadata")]
    #[test]
    fn image_metadata_is_opt_in_safe_and_reversible() {
        let (tmp, root) = setup_test_dir();
        fs::write(
            root.join("photo.jpg"),
            include_bytes!("../../tests/fixtures/sample_exif.jpg"),
        )
        .unwrap();
        let service = create_index_service(&tmp);
        let initial = FilesystemScanner::new(&service)
            .scan_directory(&root)
            .unwrap();
        assert_eq!(initial.files_indexed, 1);

        use crate::traits::SearchEngine;
        assert!(
            service
                .search(&crate::SearchQuery::new("fox"))
                .unwrap()
                .is_empty(),
            "EXIF is disabled by default"
        );
        assert_eq!(
            service
                .search(&crate::SearchQuery::new("photo"))
                .unwrap()
                .total,
            1
        );

        let enabled = FilesystemScanner::new(&service)
            .with_image_metadata(true)
            .scan_directory(&root)
            .unwrap();
        assert_eq!(enabled.files_reindexed, 1);
        assert_eq!(
            service
                .search(&crate::SearchQuery::new("fox"))
                .unwrap()
                .total,
            1
        );
        for private in ["Private", "Secret", "52"] {
            assert!(
                service
                    .search(&crate::SearchQuery::new(private))
                    .unwrap()
                    .is_empty(),
                "privacy-sensitive EXIF value '{private}' must not be indexed"
            );
        }

        let disabled = FilesystemScanner::new(&service)
            .scan_directory(&root)
            .unwrap();
        assert_eq!(disabled.files_reindexed, 1);
        assert!(
            service
                .search(&crate::SearchQuery::new("fox"))
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            service
                .search(&crate::SearchQuery::new("photo"))
                .unwrap()
                .total,
            1
        );
    }

    #[cfg(feature = "parser-doc")]
    #[test]
    fn indexes_legacy_doc_documents() {
        let (tmp, root) = setup_test_dir();
        fs::write(
            root.join("report.doc"),
            include_bytes!("../../tests/fixtures/sample.doc"),
        )
        .unwrap();

        let service = create_index_service(&tmp);
        let stats = FilesystemScanner::new(&service)
            .scan_directory(&root)
            .unwrap();
        assert_eq!(stats.files_indexed, 1);

        use crate::model::SearchQuery;
        use crate::traits::SearchEngine;
        let results = service.search(&SearchQuery::new("needle")).unwrap();
        assert_eq!(results.total, 1);
        assert_eq!(results.results[0].document.path, root.join("report.doc"));
    }

    #[test]
    fn skip_binary_files() {
        let (tmp, root) = setup_test_dir();
        let binary_content: Vec<u8> = (0..100).map(|i| (i % 32) as u8).collect();
        fs::write(root.join("data.txt"), &binary_content).unwrap();
        fs::write(root.join("text.txt"), "not binary").unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        let stats = scanner.scan_directory(&root).unwrap();
        // Binary file is indexed as metadata-only (not skipped)
        assert_eq!(stats.files_indexed, 2);
        assert_eq!(stats.files_failed, 0);
    }

    #[test]
    fn wildcard_ignore_patterns_skip_files_and_directories() {
        let (tmp, root) = setup_test_dir();
        fs::create_dir(root.join(".hidden")).unwrap();
        fs::write(root.join(".hidden/inside.txt"), "hidden dir").unwrap();
        fs::write(root.join(".secret.txt"), "hidden file").unwrap();
        fs::write(root.join("hidden.txt"), "matched file").unwrap();
        fs::write(root.join("skip.tmp"), "temporary").unwrap();
        fs::write(root.join("keep.txt"), "kept").unwrap();

        let service = create_index_service(&tmp);
        let patterns = vec![
            ".*/".to_string(),
            "hidden*".to_string(),
            "*.tmp".to_string(),
        ];
        let scanner = FilesystemScanner::with_custom_ignores(&service, &patterns);
        let stats = scanner.scan_directory(&root).unwrap();

        assert_eq!(stats.files_indexed, 2);
        assert_eq!(stats.files_discovered, 2);
    }

    #[test]
    fn dot_star_ignores_hidden_files_and_dirs_but_not_scan_root() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join(".hidden-root");
        fs::create_dir(&root).unwrap();
        fs::write(root.join(".secret.txt"), "secret").unwrap();
        fs::write(root.join("keep.txt"), "kept").unwrap();
        fs::create_dir(root.join(".cache")).unwrap();
        fs::write(root.join(".cache/data.txt"), "cached").unwrap();

        let service = create_index_service(&tmp);
        let patterns = vec![".*".to_string()];
        let stats = FilesystemScanner::with_custom_ignores(&service, &patterns)
            .scan_directory(&root)
            .unwrap();

        assert_eq!(stats.files_indexed, 1);
        assert_eq!(stats.files_discovered, 1);
    }

    #[test]
    fn rescan_prunes_newly_ignored_files() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("keep.txt"), "kept").unwrap();
        fs::write(root.join("secret.txt"), "secret").unwrap();

        let service = create_index_service(&tmp);
        let first = FilesystemScanner::new(&service)
            .scan_directory(&root)
            .unwrap();
        assert_eq!(first.files_indexed, 2);

        let second = FilesystemScanner::with_custom_ignores(&service, &["secret*".to_string()])
            .scan_directory(&root)
            .unwrap();
        assert_eq!(second.files_removed, 1);
        assert_eq!(second.files_discovered, 1);
    }

    #[test]
    fn custom_ignored_directories() {
        let (tmp, root) = setup_test_dir();
        fs::create_dir_all(root.join("custom_cache")).unwrap();
        fs::write(root.join("custom_cache/data.txt"), "data").unwrap();
        fs::write(root.join("good.txt"), "good").unwrap();

        let service = create_index_service(&tmp);
        let custom = vec!["custom_cache".to_string()];
        let scanner = FilesystemScanner::with_custom_ignores(&service, &custom);
        let stats = scanner.scan_directory(&root).unwrap();
        assert_eq!(stats.files_indexed, 1);
    }

    #[test]
    fn scan_multiple_directories() {
        let (tmp, root) = setup_test_dir();
        let dir_a = root.join("a");
        let dir_b = root.join("b");
        fs::create_dir_all(&dir_a).unwrap();
        fs::create_dir_all(&dir_b).unwrap();
        fs::write(dir_a.join("file1.txt"), "one").unwrap();
        fs::write(dir_b.join("file2.txt"), "two").unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        let stats = scanner.scan_directories(&[dir_a, dir_b]).unwrap();
        assert_eq!(stats.files_indexed, 2);
    }

    #[test]
    fn invalid_utf8_file_is_read_lossy() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("bad.txt"), [0xFF, 0xFE, b'h', b'i']).unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        let stats = scanner.scan_directory(&root).unwrap();
        assert_eq!(stats.files_indexed, 1);
    }

    #[test]
    fn unreadable_file_does_not_stop_scan() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("good1.txt"), "one").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/nonexistent/path", root.join("broken.txt")).unwrap();
        }
        fs::write(root.join("good2.txt"), "two").unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        let stats = scanner.scan_directory(&root).unwrap();
        assert!(stats.files_indexed >= 2);
    }

    #[test]
    fn statistics_are_correct() {
        let (tmp, root) = setup_test_dir();
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("a.rs"), "fn main() {}").unwrap();
        fs::write(root.join("sub/b.py"), "print('hello')").unwrap();
        fs::write(root.join("c.png"), [0x89]).unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        let stats = scanner.scan_directory(&root).unwrap();

        assert_eq!(stats.files_discovered, 3);
        assert_eq!(stats.files_indexed, 3);
        assert!(stats.directories_scanned >= 1);
    }

    // --- Fault tolerance tests ---

    #[test]
    fn corrupted_pdf_does_not_stop_scan() {
        let (tmp, root) = setup_test_dir();
        // Not a valid PDF at all
        fs::write(root.join("broken.pdf"), b"not a pdf file").unwrap();
        fs::write(root.join("good.txt"), "hello").unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        let stats = scanner.scan_directory(&root).unwrap();

        // Both files indexed — broken.pdf as metadata-only
        assert_eq!(stats.files_indexed, 2);
        assert_eq!(stats.parser_errors, 0);
        assert_eq!(stats.parser_panics, 0);
    }

    #[test]
    fn corrupted_docx_does_not_stop_scan() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("broken.docx"), b"not a docx").unwrap();
        fs::write(root.join("good.txt"), "hello").unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        let stats = scanner.scan_directory(&root).unwrap();

        // Both files indexed — broken.docx as metadata-only
        assert_eq!(stats.files_indexed, 2);
        assert_eq!(stats.parser_errors, 0);
    }

    #[test]
    fn corrupted_xlsx_does_not_stop_scan() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("broken.xlsx"), b"not an xlsx").unwrap();
        fs::write(root.join("good.txt"), "hello").unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        let stats = scanner.scan_directory(&root).unwrap();

        // Both files indexed — broken.xlsx as metadata-only
        assert_eq!(stats.files_indexed, 2);
        assert_eq!(stats.parser_errors, 0);
    }

    #[test]
    fn corrupted_pptx_does_not_stop_scan() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("broken.pptx"), b"not a pptx").unwrap();
        fs::write(root.join("good.txt"), "hello").unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        let stats = scanner.scan_directory(&root).unwrap();

        // Both files indexed — broken.pptx as metadata-only
        assert_eq!(stats.files_indexed, 2);
        assert_eq!(stats.parser_errors, 0);
    }

    #[test]
    fn corrupted_rtf_does_not_stop_scan() {
        let (tmp, root) = setup_test_dir();
        // RTF starts with {\rtf but content is garbage
        fs::write(root.join("broken.rtf"), b"{\\rtf invalid garbage content}").unwrap();
        fs::write(root.join("good.txt"), "hello").unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        let stats = scanner.scan_directory(&root).unwrap();

        // Both files indexed — broken.rtf as metadata-only
        assert_eq!(stats.files_discovered, 2);
        assert_eq!(stats.files_indexed, 2);
    }

    #[test]
    fn corrupted_odt_does_not_stop_scan() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("broken.odt"), b"not an odt").unwrap();
        fs::write(root.join("good.txt"), "hello").unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        let stats = scanner.scan_directory(&root).unwrap();

        // Both files indexed — broken.odt as metadata-only
        assert_eq!(stats.files_indexed, 2);
        assert_eq!(stats.parser_errors, 0);
    }

    #[test]
    fn multiple_failures_in_one_run() {
        let (tmp, root) = setup_test_dir();
        // Mix of valid and corrupted files
        fs::write(root.join("good1.txt"), "hello").unwrap();
        fs::write(root.join("broken.pdf"), b"not a pdf").unwrap();
        fs::write(root.join("broken.docx"), b"not a docx").unwrap();
        fs::write(root.join("broken.xlsx"), b"not an xlsx").unwrap();
        fs::write(root.join("broken.pptx"), b"not a pptx").unwrap();
        fs::write(root.join("broken.odt"), b"not an odt").unwrap();
        fs::write(root.join("good2.txt"), "world").unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        let stats = scanner.scan_directory(&root).unwrap();

        // All 7 files indexed — corrupted ones as metadata-only
        assert_eq!(stats.files_indexed, 7);
        assert_eq!(stats.parser_errors, 0);
        assert_eq!(stats.parser_panics, 0);
        assert_eq!(stats.files_discovered, 7);
    }

    #[test]
    fn indexing_continues_after_many_failures() {
        let (tmp, root) = setup_test_dir();
        // Create 10 corrupted PDF files and 5 good text files
        for i in 0..10 {
            fs::write(root.join(format!("bad{i}.pdf")), b"not a pdf").unwrap();
        }
        for i in 0..5 {
            fs::write(root.join(format!("good{i}.txt")), format!("text {i}")).unwrap();
        }

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        let stats = scanner.scan_directory(&root).unwrap();

        // All 15 files indexed — corrupted ones as metadata-only
        assert_eq!(stats.files_indexed, 15);
        assert_eq!(stats.parser_errors, 0);
        assert_eq!(stats.parser_panics, 0);
        assert_eq!(stats.files_discovered, 15);
    }

    #[test]
    fn statistics_updated_correctly_for_mixed_outcomes() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("good.txt"), "hello").unwrap();
        fs::write(root.join("broken.pdf"), b"not a pdf").unwrap();
        let binary_content: Vec<u8> = (0..100).map(|i| (i % 32) as u8).collect();
        fs::write(root.join("binary.txt"), &binary_content).unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        let stats = scanner.scan_directory(&root).unwrap();

        assert_eq!(stats.files_discovered, 3);
        // good.txt indexed normally, broken.pdf and binary.txt as metadata-only
        assert_eq!(stats.files_indexed, 3);
        assert_eq!(stats.parser_errors, 0);
        assert_eq!(stats.files_failed, 0);
        assert_eq!(stats.parser_panics, 0);
    }

    #[test]
    fn parser_name_returns_correct_names() {
        assert_eq!(parser_type_name(Path::new("test.pdf")), "PDF");
        assert_eq!(parser_type_name(Path::new("test.docx")), "DOCX");
        assert_eq!(parser_type_name(Path::new("test.xlsx")), "XLSX");
        assert_eq!(parser_type_name(Path::new("test.pptx")), "PPTX");
        assert_eq!(parser_type_name(Path::new("test.rtf")), "RTF");
        assert_eq!(parser_type_name(Path::new("test.odt")), "ODT");
        assert_eq!(parser_type_name(Path::new("test.txt")), "text");
        assert_eq!(parser_type_name(Path::new("test.rs")), "text");
    }

    // ── Metadata-based skipping tests ────────────────────────────

    #[test]
    fn first_indexing_all_files_are_indexed() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("a.txt"), "hello").unwrap();
        fs::write(root.join("b.txt"), "world").unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        let stats = scanner.scan_directory(&root).unwrap();

        assert_eq!(stats.files_indexed, 2);
        assert_eq!(stats.files_reindexed, 0);
        assert_eq!(stats.files_unchanged, 0);
    }

    #[test]
    fn second_indexing_skips_unchanged_files() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("a.txt"), "hello").unwrap();
        fs::write(root.join("b.txt"), "world").unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);

        // First scan — all files are new
        let stats1 = scanner.scan_directory(&root).unwrap();
        assert_eq!(stats1.files_indexed, 2);
        assert_eq!(stats1.files_unchanged, 0);

        // Second scan — files should be skipped as unchanged
        let stats2 = scanner.scan_directory(&root).unwrap();
        assert_eq!(stats2.files_indexed, 0);
        assert_eq!(stats2.files_unchanged, 2);
    }

    #[test]
    fn modified_file_is_reindexed() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("a.txt"), "hello").unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);

        // First scan
        let stats1 = scanner.scan_directory(&root).unwrap();
        assert_eq!(stats1.files_indexed, 1);

        // Modify the file
        fs::write(root.join("a.txt"), "hello world!").unwrap();

        // Second scan — file should be re-indexed
        let stats2 = scanner.scan_directory(&root).unwrap();
        assert_eq!(stats2.files_reindexed, 1);
        assert_eq!(stats2.files_unchanged, 0);
    }

    #[test]
    fn new_file_is_indexed_on_second_scan() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("a.txt"), "hello").unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);

        // First scan
        let stats1 = scanner.scan_directory(&root).unwrap();
        assert_eq!(stats1.files_indexed, 1);

        // Add a new file
        fs::write(root.join("b.txt"), "world").unwrap();

        // Second scan — new file should be indexed, old one skipped
        let stats2 = scanner.scan_directory(&root).unwrap();
        assert_eq!(stats2.files_indexed, 1); // b.txt is new
        assert_eq!(stats2.files_unchanged, 1); // a.txt is unchanged
    }

    #[test]
    fn parser_error_stores_metadata_only() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("broken.pdf"), b"not a pdf").unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);

        // First scan — broken.pdf indexed as metadata-only
        let stats1 = scanner.scan_directory(&root).unwrap();
        assert_eq!(stats1.files_indexed, 1);
        assert_eq!(stats1.parser_errors, 0);

        // Second scan — broken.pdf skipped because metadata unchanged
        let stats2 = scanner.scan_directory(&root).unwrap();
        assert_eq!(stats2.files_indexed, 0);
        assert_eq!(stats2.files_unchanged, 1);
    }

    #[test]
    fn commit_interval_1_commits_every_document() {
        let (tmp, root) = setup_test_dir();
        for i in 0..5 {
            fs::write(root.join(format!("file_{i}.txt")), "content").unwrap();
        }
        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service).with_commit_interval(1);
        let stats = scanner.scan_directory(&root).unwrap();
        assert_eq!(stats.files_indexed, 5);
        assert_eq!(stats.commits, 5);
    }

    #[test]
    fn commit_interval_3_commits_in_batches() {
        let (tmp, root) = setup_test_dir();
        for i in 0..10 {
            fs::write(root.join(format!("file_{i}.txt")), "content").unwrap();
        }
        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service).with_commit_interval(3);
        let stats = scanner.scan_directory(&root).unwrap();
        // commits at 3, 6, 9, then final commit for 1 remaining = 4
        assert_eq!(stats.commits, 4);
    }

    #[test]
    fn commit_interval_0_single_commit() {
        let (tmp, root) = setup_test_dir();
        for i in 0..10 {
            fs::write(root.join(format!("file_{i}.txt")), "content").unwrap();
        }
        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service).with_commit_interval(0);
        let stats = scanner.scan_directory(&root).unwrap();
        // interval=0 → no incremental commits, only final commit = 1
        assert_eq!(stats.commits, 1);
    }

    #[test]
    fn commit_interval_exceeds_file_count() {
        let (tmp, root) = setup_test_dir();
        for i in 0..5 {
            fs::write(root.join(format!("file_{i}.txt")), "content").unwrap();
        }
        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service).with_commit_interval(100);
        let stats = scanner.scan_directory(&root).unwrap();
        // 5 files < 100 interval → no incremental commit, only final = 1
        assert_eq!(stats.commits, 1);
    }

    #[test]
    fn commit_interval_exact_boundary() {
        let (tmp, root) = setup_test_dir();
        for i in 0..10 {
            fs::write(root.join(format!("file_{i}.txt")), "content").unwrap();
        }
        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service).with_commit_interval(5);
        let stats = scanner.scan_directory(&root).unwrap();
        // commits at 5, 10 → 2 commits, no final needed (remainder is 0)
        assert_eq!(stats.commits, 2);
    }

    #[test]
    fn unchanged_files_no_commit() {
        let (tmp, root) = setup_test_dir();
        for i in 0..10 {
            fs::write(root.join(format!("file_{i}.txt")), "content").unwrap();
        }
        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service).with_commit_interval(3);

        // First scan — commits happen
        let stats1 = scanner.scan_directory(&root).unwrap();
        assert!(stats1.commits > 0);

        // Second scan — all files unchanged, no indexing, no commits
        let stats2 = scanner.scan_directory(&root).unwrap();
        assert_eq!(stats2.commits, 0);
    }

    #[test]
    fn incremental_commit_makes_documents_searchable() {
        use crate::model::SearchQuery;
        use crate::traits::SearchEngine;

        let (tmp, root) = setup_test_dir();
        let service = create_index_service(&tmp);

        // First batch — 2 files, commit_interval=2 → commit after both
        fs::write(root.join("a.txt"), "apple banana").unwrap();
        fs::write(root.join("b.txt"), "blueberry").unwrap();
        let scanner = FilesystemScanner::new(&service).with_commit_interval(2);
        let stats1 = scanner.scan_directory(&root).unwrap();
        assert_eq!(stats1.commits, 1);
        assert_eq!(stats1.files_indexed, 2);

        // Search for "apple" — should be found after commit
        let response = service.search(&SearchQuery::new("apple")).unwrap();
        assert!(
            !response.results.is_empty(),
            "document 'a.txt' should be searchable after commit"
        );

        // Second batch — 2 more files, commit_interval=2 → commit after both
        fs::write(root.join("c.txt"), "cherry date").unwrap();
        fs::write(root.join("d.txt"), "elderberry").unwrap();
        let scanner2 = FilesystemScanner::new(&service).with_commit_interval(2);
        let stats2 = scanner2.scan_directory(&root).unwrap();
        assert_eq!(stats2.commits, 1);
        assert_eq!(stats2.files_indexed, 2);

        // Search for "cherry" — should be found after second commit
        let response = service.search(&SearchQuery::new("cherry")).unwrap();
        assert!(
            !response.results.is_empty(),
            "document 'c.txt' should be searchable after second commit"
        );
    }

    #[test]
    fn commit_interval_default_is_0() {
        let (tmp, _root) = setup_test_dir();
        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        // Default commit_interval is 0 (no incremental commits)
        assert_eq!(scanner.commit_interval, 0);
    }

    // ── Deleted-file reconciliation tests ────────────────────────

    #[test]
    fn deleted_file_is_removed_on_rescan() {
        use crate::model::SearchQuery;
        use crate::traits::SearchEngine;

        let (tmp, root) = setup_test_dir();
        fs::write(root.join("a.txt"), "hello apple").unwrap();
        fs::write(root.join("b.txt"), "world blueberry").unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        scanner.scan_directory(&root).unwrap();

        // Both files searchable before deletion
        let response = service.search(&SearchQuery::new("blueberry")).unwrap();
        assert_eq!(response.results.len(), 1);

        // Delete b.txt and rescan
        fs::remove_file(root.join("b.txt")).unwrap();
        let stats = scanner.scan_directory(&root).unwrap();

        assert_eq!(stats.files_removed, 1);
        assert_eq!(stats.files_unchanged, 1); // a.txt still skipped as unchanged
        assert_eq!(stats.files_indexed, 0);

        // b.txt's metadata row is gone, a.txt's remains
        let repo = service.metadata().unwrap();
        let guard = repo.lock().unwrap();
        let b_path = root.join("b.txt").to_string_lossy().to_string();
        let a_path = root.join("a.txt").to_string_lossy().to_string();
        assert!(!guard.exists(&b_path).unwrap());
        assert!(guard.exists(&a_path).unwrap());
        drop(guard);

        // Deleted content is no longer searchable
        let response = service.search(&SearchQuery::new("blueberry")).unwrap();
        assert!(
            response.results.is_empty(),
            "deleted file should no longer be searchable"
        );
    }

    #[test]
    fn files_under_other_roots_are_not_removed() {
        let (tmp, root_a) = setup_test_dir();
        let root_b = tmp.path().join("other");
        fs::create_dir(&root_b).unwrap();
        fs::write(root_a.join("a.txt"), "alpha").unwrap();
        fs::write(root_b.join("b.txt"), "beta").unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        scanner.scan_directory(&root_a).unwrap();
        scanner.scan_directory(&root_b).unwrap();

        // Delete b.txt but only rescan root_a — root_b must be untouched
        fs::remove_file(root_b.join("b.txt")).unwrap();
        let stats = scanner.scan_directory(&root_a).unwrap();
        assert_eq!(stats.files_removed, 0);

        let repo = service.metadata().unwrap();
        let guard = repo.lock().unwrap();
        let b_path = root_b.join("b.txt").to_string_lossy().to_string();
        assert!(
            guard.exists(&b_path).unwrap(),
            "files outside the scanned root must not be removed"
        );
    }

    #[test]
    fn missing_root_skips_reconciliation() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("a.txt"), "hello").unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        scanner.scan_directory(&root).unwrap();

        // Remove the whole root directory — reconciliation must not wipe
        // the index for a root that cannot be read
        fs::remove_dir_all(&root).unwrap();
        let stats = scanner.scan_directory(&root).unwrap();
        assert_eq!(stats.files_removed, 0);

        let repo = service.metadata().unwrap();
        let guard = repo.lock().unwrap();
        let a_path = root.join("a.txt").to_string_lossy().to_string();
        assert!(
            guard.exists(&a_path).unwrap(),
            "metadata must survive when the root is unreadable"
        );
    }

    #[test]
    fn rescan_with_no_changes_removes_nothing() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("a.txt"), "hello").unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        scanner.scan_directory(&root).unwrap();

        let stats = scanner.scan_directory(&root).unwrap();
        assert_eq!(stats.files_removed, 0);
        assert_eq!(stats.files_unchanged, 1);
    }

    #[test]
    fn unsupported_files_present_on_disk_are_not_removed() {
        let (tmp, root) = setup_test_dir();
        fs::write(root.join("doc.txt"), "hello").unwrap();
        fs::write(root.join("image.png"), [0x89, 0x50, 0x4E, 0x47]).unwrap();

        let service = create_index_service(&tmp);
        let scanner = FilesystemScanner::new(&service);
        let stats1 = scanner.scan_directory(&root).unwrap();
        assert_eq!(stats1.files_indexed, 2);
        assert_eq!(stats1.files_skipped, 0);

        // Rescan — the skipped image.png still exists, nothing is removed
        let stats2 = scanner.scan_directory(&root).unwrap();
        assert_eq!(stats2.files_removed, 0);
    }
}
