//! Preview service providing the public API for file previews.
//!
//! Coordinates file loading, syntax highlighting, encoding detection,
//! and search match highlighting. The GUI should communicate only
//! through this service.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::preview::encoding::Encoding;
use crate::preview::highlight::{self, HighlightedMatch};
use crate::preview::loader;
use crate::preview::loader::LoadConfig;
use crate::preview::syntax::{Style, SyntaxHighlighter};

/// Configuration for the preview service.
#[derive(Debug, Clone)]
pub struct PreviewConfig {
    /// Maximum file size for preview in bytes.
    pub max_file_size: u64,
    /// Whether to run syntect syntax highlighting over selected lines.
    pub syntax_highlighting: bool,
    /// Number of context lines shown above and below each search match.
    pub context_lines: usize,
    /// Number of leading lines shown when the query is empty or matches
    /// no literal substring in the content.
    pub fallback_lines: usize,
    /// Hard cap on the total number of lines emitted for one preview.
    pub max_total_lines: usize,
    /// Maximum rendered characters per line. Longer lines are truncated
    /// with an ellipsis so renderers bound their layout work — a single
    /// minified line can otherwise be megabytes wide.
    pub max_line_chars: usize,
    /// Maximum encoded image file size accepted for image preview.
    pub max_image_file_size: u64,
    /// Maximum source pixel count accepted for image preview.
    pub max_image_pixels: u64,
    /// Maximum edge length of a decoded preview image.
    pub max_preview_image_edge: u32,
}

impl Default for PreviewConfig {
    fn default() -> Self {
        Self {
            max_file_size: 1024 * 1024, // 1 MB
            syntax_highlighting: true,
            context_lines: 3,
            fallback_lines: 50,
            max_total_lines: 500,
            max_line_chars: 500,
            max_image_file_size: crate::preview::image_preview::DEFAULT_MAX_IMAGE_FILE_SIZE,
            max_image_pixels: crate::preview::image_preview::DEFAULT_MAX_IMAGE_PIXELS,
            max_preview_image_edge: crate::preview::image_preview::DEFAULT_MAX_PREVIEW_IMAGE_EDGE,
        }
    }
}

/// Returns the prefix of `text` that preview generation will inspect.
///
/// The result is at most `max_file_size` bytes and always ends at a UTF-8
/// character boundary.
pub fn bounded_preview_slice(text: &str, max_file_size: u64) -> &str {
    let cap = usize::try_from(max_file_size).unwrap_or(usize::MAX);
    truncate_at_char_boundary(text, cap)
}

/// Returns the longest prefix of `text` that is at most `max` bytes,
/// cut at a UTF-8 char boundary.
fn truncate_at_char_boundary(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut cut = max;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    &text[..cut]
}

/// Identifies the exact source a cached preview was built from.
///
/// Disk and in-memory fingerprints live in separate variants so an
/// index-content preview can never satisfy a disk lookup (or vice
/// versa) — the two sources may legitimately differ for the same path.
#[derive(Debug, Clone, PartialEq, Eq)]
enum CacheKey {
    /// Preview built from caller-supplied content (hash of the
    /// bounded slice that was actually highlighted).
    Content(u64),
    /// Preview read from disk, validated by size + modification time.
    Disk { len: u64, mtime_ns: Option<u128> },
}

struct CachedPreview {
    path: PathBuf,
    source: CacheKey,
    query: String,
    syntax_highlighting: bool,
    /// Whether context filtering or the total-line cap dropped lines.
    selection_truncated: bool,
    output: PreviewOutput,
}

impl CachedPreview {
    fn matches(&self, path: &Path, source: &CacheKey, query: &str, syntax: bool) -> bool {
        self.path == path
            && &self.source == source
            && self.query == query
            && self.syntax_highlighting == syntax
            && self.output.error.is_none()
    }
}

/// Maximum number of finalized previews kept for quick A/B switching.
const PREVIEW_CACHE_CAPACITY: usize = 8;

/// Hashes the highlight-relevant bytes of `text` for [`CacheKey::Content`].
fn content_fingerprint(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// Fingerprints a file's size + mtime for [`CacheKey::Disk`].
///
/// Returns `None` when metadata is unavailable or the timestamp predates
/// the Unix epoch — callers skip caching in that case rather than risk
/// stale hits.
fn disk_fingerprint(path: &Path) -> Option<CacheKey> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime_ns = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_nanos());
    Some(CacheKey::Disk {
        len: meta.len(),
        mtime_ns,
    })
}

/// Complete preview output for a file.
#[derive(Debug, Clone)]
pub struct PreviewOutput {
    /// The file path being previewed.
    pub path: PathBuf,
    /// The highlighted lines with syntax information.
    pub lines: Vec<PreviewLine>,
    /// Whether the file was truncated.
    pub truncated: bool,
    /// The detected encoding.
    pub encoding: Encoding,
    /// Whether the file is binary.
    pub is_binary: bool,
    /// Error message if loading failed.
    pub error: Option<String>,
    /// The original file size.
    pub original_size: u64,
}

/// A single line in the preview output.
#[derive(Debug, Clone)]
pub struct PreviewLine {
    /// The line number (1-indexed).
    pub line_number: usize,
    /// The plain text content of the line.
    pub text: String,
    /// Syntax-highlighted segments.
    pub syntax_spans: Vec<(usize, usize, Style)>,
    /// Search match highlights (byte offsets).
    pub match_highlights: Vec<HighlightedMatch>,
}

/// High-level preview service that coordinates all preview operations.
///
/// The service is thread-safe and can be shared across components.
/// It handles file loading, syntax detection, encoding detection,
/// and search match highlighting.
///
/// Implements `Clone` cheaply via `Arc` — all internal state is shared.
pub struct PreviewService {
    config: PreviewConfig,
    syntax_highlighter: Arc<Mutex<SyntaxHighlighter>>,
    /// LRU cache of finalized previews, keyed by path, source bytes,
    /// query, and highlighting mode.
    cache: Arc<Mutex<VecDeque<CachedPreview>>>,
}

impl Clone for PreviewService {
    fn clone(&self) -> Self {
        Self {
            config: self.config.clone(),
            syntax_highlighter: Arc::clone(&self.syntax_highlighter),
            cache: Arc::clone(&self.cache),
        }
    }
}

impl PreviewService {
    /// Creates a new preview service with the given configuration.
    pub fn new(config: PreviewConfig) -> Self {
        Self {
            config,
            syntax_highlighter: Arc::new(Mutex::new(SyntaxHighlighter::new())),
            cache: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    /// Creates a new preview service with default configuration.
    pub fn with_default_config() -> Self {
        Self::new(PreviewConfig::default())
    }

    /// Generates a preview from pre-extracted text.
    ///
    /// Selects the context lines for `query` before decorating them, then
    /// highlights only those lines. Does not access the filesystem, detect
    /// encoding, or check for binary content — the caller is responsible
    /// for providing the text to display.
    ///
    /// This is the core rendering pipeline. Use [`load_preview`] when you
    /// need to read a file from disk first, or call this directly when
    /// you already have the text (e.g., from a search result).
    ///
    /// Input beyond [`PreviewConfig::max_file_size`] is cut at a char
    /// boundary before selection and reported via `truncated`.
    pub fn generate_preview(&self, text: &str, path: &Path, query: &str) -> PreviewOutput {
        let bounded = bounded_preview_slice(text, self.config.max_file_size);
        self.generate_preview_prefix(bounded, text.len(), path, query)
    }

    /// Generates a preview from an already-bounded prefix of a source.
    ///
    /// `prefix` must be the start of a document whose full length is
    /// `original_size`. Callers that copy indexed content on the UI thread
    /// can use [`bounded_preview_slice`] to copy at most the preview cap
    /// instead of the whole document.
    pub fn generate_preview_prefix(
        &self,
        prefix: &str,
        original_size: usize,
        path: &Path,
        query: &str,
    ) -> PreviewOutput {
        let truncated = prefix.len() < original_size;
        let key = CacheKey::Content(content_fingerprint(prefix));
        if let Some(output) = self.cache_lookup(
            path,
            &key,
            query,
            Some(original_size as u64),
            Some(truncated),
        ) {
            return output;
        }

        let (mut output, selection_truncated) =
            self.build_preview(prefix, original_size as u64, truncated, path, query);
        output.truncated = truncated || selection_truncated;
        self.cache_store(path, key, query, selection_truncated, output.clone());
        output
    }

    /// Decodes an image from disk into bounded RGBA preview data.
    pub fn load_image_preview(
        &self,
        path: &Path,
    ) -> Result<crate::preview::ImagePreview, crate::preview::ImagePreviewError> {
        crate::preview::load_image_preview(
            path,
            self.config.max_image_file_size,
            self.config.max_image_pixels,
            self.config.max_preview_image_edge,
        )
    }

    /// Loads a file from disk and generates a preview.
    ///
    /// Reads the file, detects encoding, checks for binary content, and
    /// builds a context-limited preview. Results are cached so unchanged
    /// files skip both the read and preview generation.
    pub fn load_preview(&self, path: &Path, query: &str) -> PreviewOutput {
        // Check cache first — validated by a cheap stat (size + mtime)
        // so unchanged files skip both the read and preview generation.
        let disk_key = disk_fingerprint(path);
        if let Some(key) = &disk_key
            && let Some(output) = self.cache_lookup(path, key, query, None, None)
        {
            return output;
        }

        let load_config = LoadConfig {
            max_size: self.config.max_file_size,
        };

        let load_result = loader::load_file(path, &load_config);

        if load_result.is_binary {
            return PreviewOutput {
                path: path.to_path_buf(),
                lines: Vec::new(),
                truncated: false,
                encoding: load_result.encoding,
                is_binary: true,
                error: Some("Binary file preview is not available.".to_string()),
                original_size: load_result.original_size,
            };
        }

        if let Some(error) = &load_result.error {
            return PreviewOutput {
                path: path.to_path_buf(),
                lines: Vec::new(),
                truncated: false,
                encoding: load_result.encoding,
                is_binary: false,
                error: Some(error.clone()),
                original_size: load_result.original_size,
            };
        }

        let (mut output, selection_truncated) = self.build_preview(
            &load_result.content,
            load_result.original_size,
            load_result.truncated,
            path,
            query,
        );
        output.encoding = load_result.encoding;
        output.truncated = load_result.truncated || selection_truncated;

        if let Some(key) = disk_key {
            self.cache_store(path, key, query, selection_truncated, output.clone());
        }
        output
    }

    /// Builds a finalized preview from bounded source text.
    fn build_preview(
        &self,
        bounded: &str,
        original_size: u64,
        input_truncated: bool,
        path: &Path,
        query: &str,
    ) -> (PreviewOutput, bool) {
        let source_lines: Vec<&str> = bounded.lines().collect();
        let matcher = highlight::MatchQuery::new(query);
        let (indices, selection_truncated) =
            self.select_line_indices(&source_lines, &matcher, query);

        let highlighted = if self.config.syntax_highlighting && !indices.is_empty() {
            let highlighter = self
                .syntax_highlighter
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            Some(highlighter.highlight_lines_selected(bounded, path, &indices))
        } else {
            None
        };

        let mut lines = Vec::with_capacity(indices.len());
        for (position, &index) in indices.iter().enumerate() {
            let source_line = source_lines[index];
            let (spans, text) = match &highlighted {
                Some(highlighted_lines) => {
                    let line = &highlighted_lines[position];
                    (line.spans.clone(), line.text.clone())
                }
                None => (Vec::new(), source_line.to_string()),
            };
            let mut line = PreviewLine {
                line_number: index + 1,
                text,
                syntax_spans: spans,
                match_highlights: if query.is_empty() {
                    Vec::new()
                } else {
                    matcher.matches(source_line)
                },
            };
            self.cap_line_length(&mut line);
            lines.push(line);
        }

        (
            PreviewOutput {
                path: path.to_path_buf(),
                lines,
                truncated: input_truncated || selection_truncated,
                encoding: Encoding::Utf8,
                is_binary: false,
                error: None,
                original_size,
            },
            selection_truncated,
        )
    }

    /// Chooses the line indices that make up the preview.
    fn select_line_indices(
        &self,
        lines: &[&str],
        matcher: &highlight::MatchQuery,
        query: &str,
    ) -> (Vec<usize>, bool) {
        let total = lines.len();
        if total == 0 {
            return (Vec::new(), false);
        }
        let cap = self.config.max_total_lines;

        let matched: Vec<usize> = if query.is_empty() {
            Vec::new()
        } else {
            lines
                .iter()
                .enumerate()
                .filter(|(_, line)| matcher.is_match(line))
                .map(|(i, _)| i)
                .collect()
        };

        let (selected, count) = if !query.is_empty() && !matched.is_empty() {
            let ctx = self.config.context_lines;
            let mut keep = vec![false; total];
            for &i in &matched {
                let start = i.saturating_sub(ctx);
                let end = (i + ctx).min(total - 1);
                keep[start..=end].fill(true);
            }
            let count = keep.iter().filter(|&&keep| keep).count();
            let mut selected = Vec::with_capacity(cap.min(count));
            for (i, &keep) in keep.iter().enumerate() {
                if keep && selected.len() < cap {
                    selected.push(i);
                }
            }
            (selected, count)
        } else {
            // Empty query or no literal match: leading lines only.
            let count = self.config.fallback_lines.min(total);
            let selected: Vec<usize> = (0..count.min(cap)).collect();
            (selected, count)
        };

        let truncated = count < total || count > cap;
        (selected, truncated)
    }

    /// Truncates an overlong line so renderers lay out a bounded amount of
    /// text per frame, clamping offsets to the retained byte prefix.
    fn cap_line_length(&self, line: &mut PreviewLine) {
        let max = self.config.max_line_chars;
        if max == 0 || line.text.len() <= max {
            return;
        }
        let cut = truncate_at_char_boundary(&line.text, max).len();
        line.syntax_spans.retain_mut(|span| {
            if span.0 >= cut {
                return false;
            }
            span.1 = span.1.min(cut);
            true
        });
        line.match_highlights.retain_mut(|m| {
            if m.start >= cut {
                return false;
            }
            m.end = m.end.min(cut);
            true
        });
        line.text.truncate(cut);
        line.text.push('…');
        for m in &mut line.match_highlights {
            if let Some(slice) = line.text.get(m.start..m.end) {
                m.text = slice.to_string();
            }
        }
    }

    fn cache_lookup(
        &self,
        path: &Path,
        source: &CacheKey,
        query: &str,
        original_size: Option<u64>,
        input_truncated: Option<bool>,
    ) -> Option<PreviewOutput> {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let position = cache.iter().position(|entry| {
            entry.matches(path, source, query, self.config.syntax_highlighting)
        })?;
        let entry = cache.remove(position)?;
        let mut output = entry.output.clone();
        if let Some(original_size) = original_size {
            output.original_size = original_size;
        }
        if let Some(input_truncated) = input_truncated {
            output.truncated = input_truncated || entry.selection_truncated;
        }
        cache.push_back(entry);
        Some(output)
    }

    fn cache_store(
        &self,
        path: &Path,
        source: CacheKey,
        query: &str,
        selection_truncated: bool,
        output: PreviewOutput,
    ) {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(position) = cache
            .iter()
            .position(|entry| entry.matches(path, &source, query, self.config.syntax_highlighting))
        {
            cache.remove(position);
        }
        while cache.len() >= PREVIEW_CACHE_CAPACITY {
            cache.pop_front();
        }
        cache.push_back(CachedPreview {
            path: path.to_path_buf(),
            source,
            query: query.to_string(),
            syntax_highlighting: self.config.syntax_highlighting,
            selection_truncated,
            output,
        });
    }

    /// Clears the preview cache.
    pub fn clear_cache(&self) {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.clear();
    }

    /// Returns the current configuration.
    pub fn config(&self) -> &PreviewConfig {
        &self.config
    }
}

impl Default for PreviewService {
    fn default() -> Self {
        Self::with_default_config()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn create_preview_service() {
        let service = PreviewService::new(PreviewConfig::default());
        assert_eq!(service.config().max_file_size, 1024 * 1024);
    }

    #[test]
    fn preview_text_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("test.txt");
        std::fs::write(&path, "Hello, world!").unwrap();

        let service = PreviewService::new(PreviewConfig::default());
        let output = service.load_preview(&path, "");

        assert!(output.error.is_none());
        assert!(!output.is_binary);
        assert!(!output.lines.is_empty());
        assert_eq!(output.lines[0].text, "Hello, world!");
        assert_eq!(output.lines[0].line_number, 1);
    }

    #[test]
    fn preview_with_search_query() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("test.txt");
        std::fs::write(&path, "Hello world!").unwrap();

        let service = PreviewService::new(PreviewConfig::default());
        let output = service.load_preview(&path, "world");

        assert!(!output.lines[0].match_highlights.is_empty());
        assert_eq!(output.lines[0].match_highlights[0].text, "world");
    }

    #[test]
    fn preview_binary_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("test.bin");
        std::fs::write(&path, vec![0x00, 0x01, 0x02]).unwrap();

        let service = PreviewService::new(PreviewConfig::default());
        let output = service.load_preview(&path, "");

        assert!(output.is_binary);
        assert!(output.error.is_some());
    }

    #[test]
    fn preview_nonexistent_file() {
        let path = PathBuf::from("/nonexistent/file.txt");
        let service = PreviewService::new(PreviewConfig::default());
        let output = service.load_preview(&path, "");

        assert!(output.error.is_some());
    }

    #[test]
    fn preview_multiline() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("test.txt");
        std::fs::write(&path, "line 1\nline 2\nline 3").unwrap();

        let service = PreviewService::new(PreviewConfig::default());
        let output = service.load_preview(&path, "");

        assert_eq!(output.lines.len(), 3);
        assert_eq!(output.lines[0].line_number, 1);
        assert_eq!(output.lines[1].line_number, 2);
        assert_eq!(output.lines[2].line_number, 3);
    }

    #[test]
    fn preview_cache_works() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("test.txt");
        std::fs::write(&path, "Hello").unwrap();

        let service = PreviewService::new(PreviewConfig::default());
        let output1 = service.load_preview(&path, "");
        let output2 = service.load_preview(&path, "");

        // Should return cached result (same content)
        assert_eq!(output1.lines.len(), output2.lines.len());
    }

    #[test]
    fn clear_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("test.txt");
        std::fs::write(&path, "Hello").unwrap();

        let service = PreviewService::new(PreviewConfig::default());
        let _ = service.load_preview(&path, "");
        service.clear_cache();

        // Cache should be empty now
        let cache = service.cache.lock().unwrap();
        assert!(cache.is_empty());
    }

    #[test]
    fn preview_empty_query() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("test.txt");
        std::fs::write(&path, "Hello").unwrap();

        let service = PreviewService::new(PreviewConfig::default());
        let output = service.load_preview(&path, "");

        // Empty query should not add highlights
        for line in &output.lines {
            assert!(line.match_highlights.is_empty());
        }
    }

    #[test]
    fn preview_truncated_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("large.txt");
        let content = "x".repeat(2000);
        std::fs::write(&path, &content).unwrap();

        let config = PreviewConfig {
            max_file_size: 1024,
            ..Default::default()
        };
        let service = PreviewService::new(config);
        let output = service.load_preview(&path, "");

        assert!(output.truncated);
    }

    #[test]
    fn preview_default_config() {
        let service = PreviewService::with_default_config();
        assert_eq!(service.config().max_file_size, 1024 * 1024);
    }

    #[test]
    fn preview_case_insensitive_search() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("test.txt");
        std::fs::write(&path, "Hello World").unwrap();

        let service = PreviewService::new(PreviewConfig::default());
        let output = service.load_preview(&path, "hello");

        assert!(!output.lines[0].match_highlights.is_empty());
    }

    #[test]
    fn generate_preview_basic() {
        let service = PreviewService::with_default_config();
        let output = service.generate_preview("Hello, world!", Path::new("test.txt"), "");

        assert!(output.error.is_none());
        assert!(!output.is_binary);
        assert!(!output.lines.is_empty());
        assert_eq!(output.lines[0].text, "Hello, world!");
        assert_eq!(output.lines[0].line_number, 1);
    }

    #[test]
    fn generate_preview_with_query() {
        let service = PreviewService::with_default_config();
        let output = service.generate_preview("Hello world", Path::new("test.txt"), "world");

        assert!(!output.lines[0].match_highlights.is_empty());
        assert_eq!(output.lines[0].match_highlights[0].text, "world");
    }

    #[test]
    fn generate_preview_multiline() {
        let service = PreviewService::with_default_config();
        let output = service.generate_preview("line 1\nline 2\nline 3", Path::new("test.txt"), "");

        assert_eq!(output.lines.len(), 3);
        assert_eq!(output.lines[0].line_number, 1);
        assert_eq!(output.lines[1].line_number, 2);
        assert_eq!(output.lines[2].line_number, 3);
    }

    #[test]
    fn generate_preview_empty_query() {
        let service = PreviewService::with_default_config();
        let output = service.generate_preview("Hello", Path::new("test.txt"), "");

        for line in &output.lines {
            assert!(line.match_highlights.is_empty());
        }
    }

    #[test]
    fn generate_preview_case_insensitive_search() {
        let service = PreviewService::with_default_config();
        let output = service.generate_preview("Hello World", Path::new("test.txt"), "hello");

        assert!(!output.lines[0].match_highlights.is_empty());
    }

    fn multiline_content(n: usize, needle_line: usize, needle: &str) -> String {
        (1..=n)
            .map(|i| {
                if i == needle_line {
                    format!("line {i} has {needle} inside")
                } else {
                    format!("line {i} has nothing")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn preview_context_window_around_matches() {
        let content = multiline_content(20, 10, "target");
        let service = PreviewService::with_default_config();
        let output = service.generate_preview(&content, Path::new("test.txt"), "target");

        // Match on line 10 ± 3 context → lines 7..=13
        let numbers: Vec<usize> = output.lines.iter().map(|l| l.line_number).collect();
        assert_eq!(numbers, (7..=13).collect::<Vec<_>>());
        assert!(output.truncated);
        // The matched line keeps its highlight
        let matched_line = output.lines.iter().find(|l| l.line_number == 10).unwrap();
        assert!(!matched_line.match_highlights.is_empty());
        // Context lines have no highlights
        let context_line = output.lines.iter().find(|l| l.line_number == 7).unwrap();
        assert!(context_line.match_highlights.is_empty());
    }

    #[test]
    fn preview_context_preserves_original_line_numbers() {
        let content = multiline_content(30, 20, "needle");
        let service = PreviewService::with_default_config();
        let output = service.generate_preview(&content, Path::new("test.txt"), "needle");

        assert_eq!(output.lines.first().unwrap().line_number, 17);
        assert_eq!(output.lines.last().unwrap().line_number, 23);
        assert_eq!(output.lines.len(), 7);
    }

    #[test]
    fn preview_merges_overlapping_windows() {
        // Same query matches on lines 5 and 9; context 3 gives windows
        // 2..=7 and 6..=12 which overlap and merge to a contiguous block.
        let mut lines: Vec<String> = (1..=20).map(|i| format!("line {i}")).collect();
        lines[4] = "line 5 has alpha here".to_string();
        lines[8] = "line 9 has alpha here".to_string();
        let service = PreviewService::with_default_config();
        let output = service.generate_preview(&lines.join("\n"), Path::new("test.txt"), "alpha");

        let numbers: Vec<usize> = output.lines.iter().map(|l| l.line_number).collect();
        assert_eq!(numbers, (2..=12).collect::<Vec<_>>());
    }

    #[test]
    fn preview_empty_query_falls_back_to_leading_lines() {
        let content = multiline_content(80, 1, "unused");
        let service = PreviewService::with_default_config();
        let output = service.generate_preview(&content, Path::new("test.txt"), "");

        assert_eq!(output.lines.len(), 50);
        assert_eq!(output.lines[0].line_number, 1);
        assert_eq!(output.lines[49].line_number, 50);
        assert!(output.truncated);
    }

    #[test]
    fn preview_no_literal_match_falls_back_to_leading_lines() {
        let content = multiline_content(80, 40, "present");
        let service = PreviewService::with_default_config();
        // Query is not a literal substring of any line
        let output = service.generate_preview(&content, Path::new("test.txt"), "absent-query");

        assert_eq!(output.lines.len(), 50);
        assert!(output.truncated);
        for line in &output.lines {
            assert!(line.match_highlights.is_empty());
        }
    }

    #[test]
    fn preview_max_total_lines_cap() {
        let content = multiline_content(100, 50, "everywhere");
        let config = PreviewConfig {
            context_lines: 3,
            max_total_lines: 5,
            ..Default::default()
        };
        let service = PreviewService::new(config);
        let output = service.generate_preview(&content, Path::new("test.txt"), "everywhere");

        assert_eq!(output.lines.len(), 5);
        assert!(output.truncated);
    }

    #[test]
    fn preview_small_file_unfiltered_with_empty_query() {
        let service = PreviewService::with_default_config();
        let output = service.generate_preview("a\nb\nc", Path::new("test.txt"), "");

        assert_eq!(output.lines.len(), 3);
        assert!(!output.truncated);
    }

    #[test]
    fn cache_reuse_clears_stale_highlights_for_empty_query() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("test.txt");
        std::fs::write(&path, "Hello world, brave world").unwrap();

        let service = PreviewService::with_default_config();
        let first = service.load_preview(&path, "world");
        assert!(!first.lines[0].match_highlights.is_empty());

        // Second call hits the cache with an empty query — highlights
        // from the cached first query must not leak through.
        let second = service.load_preview(&path, "");
        for line in &second.lines {
            assert!(line.match_highlights.is_empty());
        }
    }

    #[test]
    fn cache_reuse_recomputes_context_per_query() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("test.txt");
        // Matches on line 3 and line 18 of the same cached file.
        let mut lines: Vec<String> = (1..=20).map(|i| format!("line {i}")).collect();
        lines[2] = "line 3 has alpha".to_string();
        lines[17] = "line 18 has omega".to_string();
        std::fs::write(&path, lines.join("\n")).unwrap();

        let service = PreviewService::with_default_config();
        let first = service.load_preview(&path, "alpha");
        let first_numbers: Vec<usize> = first.lines.iter().map(|l| l.line_number).collect();
        assert_eq!(first_numbers, (1..=6).collect::<Vec<_>>());

        // Same cached file, query matching a different line — context moves.
        let second = service.load_preview(&path, "omega");
        let second_numbers: Vec<usize> = second.lines.iter().map(|l| l.line_number).collect();
        assert_eq!(second_numbers, (15..=20).collect::<Vec<_>>());
    }

    #[test]
    fn generate_preview_caps_input_to_max_file_size() {
        let config = PreviewConfig {
            max_file_size: 64,
            ..Default::default()
        };
        let service = PreviewService::new(config);
        let content = "line one\nline two\n".repeat(10); // 180 bytes
        let output = service.generate_preview(&content, Path::new("test.txt"), "");

        assert!(output.truncated);
        assert_eq!(output.original_size, 180);
        // Highlighting and matching only saw the bounded slice; line
        // texts (without newlines) therefore fit well within the cap.
        let total: usize = output.lines.iter().map(|l| l.text.len()).sum();
        assert!(total < 64, "highlighted content exceeded cap: {total}");
        assert!(!output.lines.is_empty());
    }

    #[test]
    fn generate_preview_truncates_overlong_lines() {
        let service = PreviewService::with_default_config(); // max_line_chars = 500
        let long = "a".repeat(5_000);
        let content = format!("{long}\nshort needle line");
        let output = service.generate_preview(&content, Path::new("test.rs"), "aaaaa");

        let capped = output
            .lines
            .iter()
            .find(|l| l.text.starts_with('a'))
            .expect("long line present");
        assert_eq!(capped.text.chars().count(), 501); // 500 chars + ellipsis
        assert!(capped.text.ends_with('…'));

        // Offsets and spans stay within the cut so renderers never walk
        // past the truncated text.
        for span in &capped.syntax_spans {
            assert!(span.0 < 500 && span.1 <= 500, "span out of range: {span:?}");
        }
        for m in &capped.match_highlights {
            assert!(m.start < m.end && m.end <= 500, "match out of range: {m:?}");
            assert_eq!(m.text, &capped.text[m.start..m.end]);
        }
        assert!(!capped.match_highlights.is_empty());
    }

    #[test]
    fn generate_preview_short_lines_untouched_by_line_cap() {
        let service = PreviewService::with_default_config();
        let output = service.generate_preview("hello world", Path::new("test.txt"), "world");

        assert_eq!(output.lines[0].text, "hello world");
        assert!(!output.truncated);
    }

    #[test]
    fn generate_preview_cache_hit_reuses_highlighted_lines() {
        let service = PreviewService::with_default_config();
        let path = Path::new("test.txt");
        let first = service.generate_preview("hello world", path, "");
        assert_eq!(first.lines[0].text, "hello world");

        // Poison the cached entry: a hit must surface the marker
        // without re-running syntax highlighting.
        {
            let mut cache = service.cache.lock().unwrap();
            let entry = cache.back_mut().expect("entry cached after first call");
            entry.output.lines[0].text = "POISON".to_string();
        }

        let second = service.generate_preview("hello world", path, "");
        assert_eq!(
            second.lines[0].text, "POISON",
            "second call must hit the cache"
        );
    }

    #[test]
    fn generate_preview_cache_invalidated_on_content_change() {
        let service = PreviewService::with_default_config();
        let path = Path::new("test.txt");
        let first = service.generate_preview("alpha content", path, "");
        let second = service.generate_preview("beta content", path, "");

        assert!(first.lines.iter().any(|l| l.text.contains("alpha")));
        assert!(
            second.lines.iter().any(|l| l.text.contains("beta")),
            "changed content must re-highlight, not serve stale lines"
        );
    }

    #[test]
    fn generate_preview_cache_hit_reports_current_envelope() {
        let config = PreviewConfig {
            max_file_size: 16,
            ..Default::default()
        };
        let service = PreviewService::new(config);
        let path = Path::new("test.txt");

        let first = service.generate_preview("0123456789abcdefX", path, ""); // 17 B
        assert!(first.truncated);
        assert_eq!(first.original_size, 17);

        // Identical bounded slice (cache hit) but the input itself is
        // now exactly the cap — envelope facts must come from this call.
        let second = service.generate_preview("0123456789abcdef", path, "");
        assert_eq!(second.original_size, 16, "hit reports current input size");
        assert!(!second.truncated, "hit reports current truncation");
    }

    #[test]
    fn load_preview_disk_cache_invalidated_on_file_change() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("test.txt");
        std::fs::write(&path, "first version").unwrap();

        let service = PreviewService::with_default_config();
        let first = service.load_preview(&path, "");
        assert!(first.lines.iter().any(|l| l.text.contains("first")));

        std::fs::write(&path, "second version, longer than before").unwrap();
        let second = service.load_preview(&path, "");
        assert!(
            second.lines.iter().any(|l| l.text.contains("second")),
            "changed file must re-read, not serve stale lines"
        );
    }

    #[test]
    fn plain_preview_skips_syntax_spans() {
        let service = PreviewService::new(PreviewConfig {
            syntax_highlighting: false,
            ..Default::default()
        });
        let output = service.generate_preview("fn main() {}", Path::new("test.rs"), "main");

        assert_eq!(output.lines.len(), 1);
        assert!(output.lines[0].syntax_spans.is_empty());
        assert!(!output.lines[0].match_highlights.is_empty());
    }

    #[test]
    fn preview_only_highlights_selected_lines() {
        let service = PreviewService::with_default_config();
        let content = (1..=200)
            .map(|i| {
                if i == 120 {
                    format!("let needle_{i} = 1;")
                } else {
                    format!("let other_{i} = 0;")
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let output = service.generate_preview(&content, Path::new("test.rs"), "needle_120");

        assert_eq!(output.lines.len(), 7);
        assert_eq!(output.lines[0].line_number, 117);
        assert!(
            output
                .lines
                .iter()
                .all(|line| !line.syntax_spans.is_empty())
        );
    }

    #[test]
    fn generate_preview_prefix_copies_bounded_source_metadata() {
        let config = PreviewConfig {
            max_file_size: 16,
            syntax_highlighting: false,
            ..Default::default()
        };
        let service = PreviewService::new(config);
        let content = "alpha\nbeta\ngamma\ndelta\n";
        let prefix = bounded_preview_slice(content, 16);
        let output = service.generate_preview_prefix(prefix, content.len(), Path::new("a.txt"), "");

        assert!(output.truncated);
        assert_eq!(output.original_size, content.len() as u64);
    }

    #[test]
    fn preview_cache_keeps_recent_entries_up_to_capacity() {
        let service = PreviewService::with_default_config();
        for i in 0..PREVIEW_CACHE_CAPACITY + 2 {
            let path = PathBuf::from(format!("file_{i}.txt"));
            let content = if i == 0 {
                "alpha content".to_string()
            } else {
                format!("file {i} content")
            };
            service.generate_preview(&content, &path, "");
        }
        let cache = service.cache.lock().unwrap();
        assert_eq!(cache.len(), PREVIEW_CACHE_CAPACITY);
        assert!(
            cache
                .iter()
                .all(|entry| entry.path != Path::new("file_0.txt"))
        );

        // The most recent entries remain cached and return their own text.
        drop(cache);
        let recent = service.generate_preview("file 9 content", Path::new("file_9.txt"), "");
        assert_eq!(recent.lines[0].text, "file 9 content");
    }

    #[test]
    fn disk_and_content_cache_entries_do_not_cross() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("test.txt");
        std::fs::write(&path, "disk text").unwrap();

        let service = PreviewService::with_default_config();
        let memory = service.generate_preview("memory text", &path, "");
        let disk = service.load_preview(&path, "");

        assert!(memory.lines.iter().any(|l| l.text.contains("memory text")));
        assert!(
            disk.lines.iter().any(|l| l.text.contains("disk text")),
            "disk lookup must not be satisfied by a content-cache entry"
        );
    }
}
