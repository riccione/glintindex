use std::cell::UnsafeCell;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tantivy::collector::{Count, TopDocs};
use tantivy::query::{BooleanQuery, FuzzyTermQuery, Occur, QueryParser};
use tantivy::tokenizer::{LowerCaser, RemoveLongFilter, SimpleTokenizer, TextAnalyzer};
use tantivy::{Index, IndexReader, IndexWriter, ReloadPolicy, Searcher, Term};

use crate::error::{GlintIndexError, Result};
use crate::metadata::{FileMetadata, Repository};
use crate::model::{Document, SearchQuery, SearchResponse};
use crate::traits::{DocumentIndexer, SearchEngine};

use super::mapper::{document_to_tantivy, tantivy_to_search_result};
use super::schema::{IndexFields, create_schema};
use super::statistics::IndexStatistics;

/// Content-policy state stored in `FileMetadata::parser_version`.
pub const CONTENT_STATE_METADATA_ONLY: i32 = 0;
/// Content extraction succeeded or EXIF metadata was extracted.
pub const CONTENT_STATE_INDEXED: i32 = 1;
/// Content extraction was requested but unavailable (binary, corrupt, too large).
pub const CONTENT_STATE_UNAVAILABLE: i32 = 2;

/// Minimum token length for distance-1 typo tolerance.
///
/// Short tokens (3–4 chars) use pure starts-with matching only: one edit
/// is a large fraction of such a word, so distance-1 fuzzy matches drag
/// in unrelated neighbors (e.g. "sals" matching "sale", "salt", "sass").
/// Tokens of this length or more keep full distance-1 prefix + whole-word
/// fuzzy matching (e.g. "progamming" → "programming").
const FUZZY_MIN_TOKEN_LEN: usize = 5;

/// The default number of writer heap bytes (50 MB).
const DEFAULT_WRITER_HEAP: usize = 50_000_000;

/// A high-level search index service built on Tantivy.
///
/// `IndexService` owns all Tantivy resources and exposes an
/// application-specific API. Callers never interact with Tantivy types
/// directly.
///
/// The service is designed to be shared across threads via `Arc`.
///
/// # Examples
///
/// ```no_run
/// use glintindex_core::index::IndexService;
/// use std::path::Path;
///
/// let service = IndexService::open_or_create(Path::new("/tmp/my-index")).unwrap();
/// ```
pub struct IndexService {
    index: Index,
    writer: UnsafeCell<Option<IndexWriter>>,
    reader: IndexReader,
    fields: Arc<IndexFields>,
    index_path: PathBuf,
    metadata: Option<Mutex<Repository>>,
    /// Buffered metadata records awaiting batch flush to SQLite.
    metadata_buffer: Mutex<Vec<FileMetadata>>,
}

// SAFETY: IndexWriter is Send. All mutable access to the writer goes
// through methods that take &self and are not called concurrently.
unsafe impl Send for IndexService {}

impl IndexService {
    /// Opens an existing index or creates a new one at the given path.
    ///
    /// If the directory does not exist, it is created along with
    /// any necessary parent directories.
    ///
    /// # Errors
    ///
    /// Returns [`GlintIndexError::Index`] if the index cannot be
    /// created or opened.
    pub fn open_or_create(index_path: &Path) -> Result<Self> {
        std::fs::create_dir_all(index_path)?;

        let (schema, fields) = create_schema();

        // Try to open an existing index; if schema doesn't match, recreate.
        let index = match Index::open_in_dir(index_path) {
            Ok(existing) => {
                if existing.schema() == schema {
                    existing
                } else {
                    tracing::info!(
                        target: "glintindex::index",
                        "schema mismatch detected, recreating index"
                    );
                    // Drop old index to release file handles / memory maps
                    drop(existing);
                    // Remove all index files but preserve the directory
                    if let Ok(entries) = std::fs::read_dir(index_path) {
                        for entry in entries.flatten() {
                            let path = entry.path();
                            if path.is_file() {
                                let _ = std::fs::remove_file(&path);
                            }
                        }
                    }
                    Index::create_in_dir(index_path, schema)?
                }
            }
            Err(_) => {
                // No existing index or unrecognizable error — create fresh
                Index::create_in_dir(index_path, schema)?
            }
        };

        // Register a custom tokenizer that strips tokens longer than 40
        // characters. This prevents Tantivy's SimpleTokenizer from spinning
        // on corrupted text (e.g. raw byte streams from broken PDF extraction)
        // where there are no whitespace boundaries for millions of characters.
        let tokenizer = TextAnalyzer::builder(SimpleTokenizer::default())
            .filter(RemoveLongFilter::limit(40))
            .filter(LowerCaser)
            .build();
        index.tokenizers().register("default", tokenizer);

        let writer = index.writer(DEFAULT_WRITER_HEAP)?;
        let reader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::OnCommitWithDelay)
            .try_into()?;

        let fields = Arc::new(fields);

        // Initialize metadata database
        let db_path = index_path.join("metadata.db");
        let metadata = Repository::initialize(&db_path).ok();

        Ok(Self {
            index,
            writer: UnsafeCell::new(Some(writer)),
            reader,
            fields,
            index_path: index_path.to_path_buf(),
            metadata: metadata.map(Mutex::new),
            metadata_buffer: Mutex::new(Vec::new()),
        })
    }

    /// Returns `true` if an index exists at the given path.
    pub fn index_exists(index_path: &Path) -> bool {
        index_path.exists() && index_path.join("meta.json").exists()
    }

    /// Returns the path where this index is stored.
    pub fn index_path(&self) -> &Path {
        &self.index_path
    }

    /// Buffers a metadata record for later batch flush to SQLite.
    fn buffer_metadata(&self, document: &Document, content_state: i32) {
        let meta = FileMetadata {
            path: document.path.to_string_lossy().to_string(),
            size: document.size as i64,
            modified: document
                .modified
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0),
            hash: None,
            mime: None,
            parser_version: content_state,
            indexed_at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0),
        };
        if let Ok(mut buffer) = self.metadata_buffer.lock() {
            buffer.push(meta);
        }
    }

    /// Flushes buffered metadata to the database in a single transaction.
    pub fn flush_metadata_buffer(&self) -> Result<()> {
        let buffer = {
            let Ok(mut guard) = self.metadata_buffer.lock() else {
                return Ok(());
            };
            std::mem::take(&mut *guard)
        };

        if !buffer.is_empty()
            && let Some(ref repo) = self.metadata
            && let Ok(mut guard) = repo.lock()
        {
            guard.upsert_batch(&buffer)?;
        }
        Ok(())
    }

    /// Returns a reference to the metadata repository, if available.
    pub fn metadata(&self) -> Option<&Mutex<Repository>> {
        self.metadata.as_ref()
    }

    /// Returns exclusive mutable access to the writer.
    ///
    /// Callers must hold the outer `IndexService` mutex for the duration of
    /// the operation; the inner writer is temporarily absent only while
    /// quiescing for clear-and-reclaim.
    #[allow(clippy::mut_from_ref)]
    fn writer_mut(&self) -> &mut IndexWriter {
        // SAFETY: IndexService access is serialized by its outer mutex and
        // no method holds a writer borrow across another writer access.
        unsafe {
            (*self.writer.get())
                .as_mut()
                .expect("index writer must be present outside clear-and-reclaim")
        }
    }

    /// Commits all pending changes to the index.
    ///
    /// This must be called after adding, updating, or removing
    /// documents to make them visible to search.
    ///
    /// # Errors
    ///
    /// Returns [`GlintIndexError::Index`] if the commit fails.
    pub fn commit(&self) -> Result<()> {
        self.writer_mut().commit()?;
        self.reader.reload()?;
        Ok(())
    }

    /// Reloads the index reader to reflect recent commits.
    ///
    /// # Errors
    ///
    /// Returns [`GlintIndexError::Index`] if the reload fails.
    pub fn reload_reader(&self) -> Result<()> {
        self.reader.reload()?;
        Ok(())
    }

    /// Retrieves statistics about the current index state.
    ///
    /// # Errors
    ///
    /// Returns [`GlintIndexError::Index`] if the statistics
    /// cannot be retrieved.
    pub fn statistics(&self) -> Result<IndexStatistics> {
        let searcher = self.reader.searcher();
        let indexed_documents = searcher.num_docs();
        let index_size_bytes = self.calculate_index_size()?;
        Ok(IndexStatistics::new(indexed_documents, index_size_bytes))
    }

    fn calculate_index_size(&self) -> Result<u64> {
        let mut total = 0u64;
        for entry in walkdir::WalkDir::new(&self.index_path) {
            let entry = entry.map_err(|err| {
                let io_err = err
                    .into_io_error()
                    .unwrap_or_else(|| std::io::Error::other("failed to walk index directory"));
                GlintIndexError::Io(io_err)
            })?;
            if entry.file_type().is_file() {
                let metadata = entry.metadata().map_err(|err| {
                    let io_err = err.into_io_error().unwrap_or_else(|| {
                        std::io::Error::other("failed to read index entry metadata")
                    });
                    GlintIndexError::Io(io_err)
                })?;
                total = total.saturating_add(metadata.len());
            }
        }
        Ok(total)
    }

    /// Removes the index directory from disk.
    ///
    /// The service must not be used after calling this method.
    ///
    /// # Errors
    ///
    /// Returns [`GlintIndexError::Io`] if the directory cannot
    /// be removed.
    pub fn delete_index(&self) -> Result<()> {
        std::fs::remove_dir_all(&self.index_path)?;
        Ok(())
    }

    fn search_inner(&self, query: &SearchQuery) -> Result<SearchResponse> {
        if query.is_empty() {
            return Ok(SearchResponse::new(Vec::new(), 0, 0, 0));
        }

        let searcher = self.reader.searcher();

        // Build the standard full-text query
        let text_fields = vec![self.fields.filename, self.fields.content];
        let query_parser = QueryParser::for_index(&self.index, text_fields);

        let standard_query = query_parser
            .parse_query(&query.query)
            .map_err(|e| GlintIndexError::Search(format!("failed to parse query: {e}")))?;

        // Build prefix queries for tokens >= 3 characters that are
        // absent from the index (typo tolerance only where needed).
        // With fuzzy off, prefixes degrade to exact starts-with so
        // partial-word matching survives without distance-1 neighbors.
        let prefix_query = self.build_prefix_query(&searcher, &query.query, query.fuzzy);

        // Build whole-word fuzzy queries for the same absent tokens.
        let fuzzy_query = if query.fuzzy {
            self.build_fuzzy_query(&searcher, &query.query)
        } else {
            None
        };

        // Combine standard, prefix, and fuzzy queries
        let combined_query: Box<dyn tantivy::query::Query> = {
            let mut sub_queries: Vec<(Occur, Box<dyn tantivy::query::Query>)> = Vec::new();
            sub_queries.push((Occur::Should, standard_query));
            if let Some(prefix_q) = prefix_query {
                sub_queries.push((Occur::Should, prefix_q));
            }
            if let Some(fuzzy_q) = fuzzy_query {
                sub_queries.push((Occur::Should, fuzzy_q));
            }
            Box::new(BooleanQuery::new(sub_queries))
        };

        // Single-pass search: fetch total count + top docs in one Tantivy execution.
        // `search_limit` ensures we fetch enough documents to cover both the skip
        // (offset) and the page (limit). Clamped to ≥ 1 because tantivy's
        // TopDocs::with_limit panics on zero (direct SearchQuery construction
        // can bypass SearchQuery::paged's clamps).
        let search_limit = query.offset.saturating_add(query.limit).max(1);
        let (total_hits, top_docs) = searcher.search(
            &*combined_query,
            &(Count, TopDocs::with_limit(search_limit).order_by_score()),
        )?;

        let paginated: Vec<_> = top_docs
            .into_iter()
            .skip(query.offset)
            .take(query.limit)
            .collect();

        let mut results = Vec::with_capacity(paginated.len());

        for (score, doc_address) in paginated {
            let doc: tantivy::TantivyDocument = searcher.doc(doc_address)?;
            let snippet = self
                .generate_snippet(&doc, &*combined_query)
                .unwrap_or_default();

            if let Some(result) = tantivy_to_search_result(&doc, score, snippet, &self.fields) {
                results.push(result);
            }
        }

        Ok(SearchResponse::new(
            results,
            total_hits,
            query.offset,
            query.limit,
        ))
    }

    /// Returns `true` if the lowercased token exists verbatim in the
    /// given field's inverted index (any segment).
    ///
    /// Used to gate typo-tolerance: a token that already matches the
    /// index exactly must not also pull in distance-1 neighbors.
    fn term_exists(&self, searcher: &Searcher, field: tantivy::schema::Field, token: &str) -> bool {
        searcher.segment_readers().iter().any(|segment| {
            segment
                .inverted_index(field)
                .map(|inv| {
                    inv.terms()
                        .get(token.as_bytes())
                        .map(|info| info.is_some())
                        .unwrap_or(false)
                })
                .unwrap_or(false)
        })
    }

    /// Builds prefix queries for search tokens with length >= 3.
    ///
    /// For each token in the query that is at least 3 characters long
    /// (after normalization), creates a prefix query using
    /// `FuzzyTermQuery::new_prefix` with distance 1. This performs
    /// a typo-tolerant prefix match against the inverted index's FST.
    ///
    /// A (token, field) pair is skipped when the token already exists
    /// verbatim in that field — the standard query can match it exactly,
    /// and adding a fuzzy prefix would only drag in unrelated neighbors
    /// (e.g. "salsa" matching "balsa"/"sale").
    ///
    /// Typo tolerance is length-scaled ([`FUZZY_MIN_TOKEN_LEN`]): tokens
    /// shorter than the threshold use a pure starts-with prefix (distance
    /// 0); longer tokens keep distance 1 when `allow_fuzzy` is set —
    /// otherwise every token uses distance 0 (exact starts-with only).
    ///
    /// Tokens shorter than 3 characters only get exact-match queries
    /// to avoid overly broad results.
    fn build_prefix_query(
        &self,
        searcher: &Searcher,
        query: &str,
        allow_fuzzy: bool,
    ) -> Option<Box<dyn tantivy::query::Query>> {
        let mut sub_queries: Vec<(Occur, Box<dyn tantivy::query::Query>)> = Vec::new();

        for term_str in query.split_whitespace() {
            let normalized = term_str.to_lowercase();
            if normalized.len() < 3 {
                continue;
            }

            let distance: u8 = if allow_fuzzy && normalized.len() >= FUZZY_MIN_TOKEN_LEN {
                1
            } else {
                0
            };

            if !self.term_exists(searcher, self.fields.filename, &normalized) {
                let filename_term = Term::from_field_text(self.fields.filename, &normalized);
                let filename_prefix = FuzzyTermQuery::new_prefix(filename_term, distance, true);
                sub_queries.push((Occur::Should, Box::new(filename_prefix)));
            }

            if !self.term_exists(searcher, self.fields.content, &normalized) {
                let content_term = Term::from_field_text(self.fields.content, &normalized);
                let content_prefix = FuzzyTermQuery::new_prefix(content_term, distance, true);
                sub_queries.push((Occur::Should, Box::new(content_prefix)));
            }
        }

        if sub_queries.is_empty() {
            None
        } else {
            Some(Box::new(BooleanQuery::new(sub_queries)))
        }
    }

    /// Builds fuzzy queries for search tokens with length >= 3.
    ///
    /// For each token, creates a full-term fuzzy match using
    /// `FuzzyTermQuery` with Damerau-Levenshtein distance 1.
    /// This catches single-character typos (e.g. "progamming" → "programming").
    ///
    /// A (token, field) pair is skipped when the token already exists
    /// verbatim in that field — fuzzy matches are a fallback for typos,
    /// not a supplement to exact matches. Without this gating, a query
    /// like "salsa" returns every document containing a distance-1
    /// neighbor ("balsa", "sale", …) alongside the real hit.
    ///
    /// Only tokens of [`FUZZY_MIN_TOKEN_LEN`] characters or more get
    /// whole-word fuzzy matching — distance 1 on a 3–4 char token
    /// matches too many unrelated words (e.g. "sals" → "sale", "salt").
    fn build_fuzzy_query(
        &self,
        searcher: &Searcher,
        query: &str,
    ) -> Option<Box<dyn tantivy::query::Query>> {
        let mut sub_queries: Vec<(Occur, Box<dyn tantivy::query::Query>)> = Vec::new();

        for term_str in query.split_whitespace() {
            let normalized = term_str.to_lowercase();
            if normalized.len() < FUZZY_MIN_TOKEN_LEN {
                continue;
            }

            if !self.term_exists(searcher, self.fields.filename, &normalized) {
                let filename_term = Term::from_field_text(self.fields.filename, &normalized);
                sub_queries.push((
                    Occur::Should,
                    Box::new(FuzzyTermQuery::new(filename_term, 1, true)),
                ));
            }

            if !self.term_exists(searcher, self.fields.content, &normalized) {
                let content_term = Term::from_field_text(self.fields.content, &normalized);
                sub_queries.push((
                    Occur::Should,
                    Box::new(FuzzyTermQuery::new(content_term, 1, true)),
                ));
            }
        }

        if sub_queries.is_empty() {
            None
        } else {
            Some(Box::new(BooleanQuery::new(sub_queries)))
        }
    }

    fn generate_snippet(
        &self,
        doc: &tantivy::TantivyDocument,
        query: &dyn tantivy::query::Query,
    ) -> Option<String> {
        let mut snippet_generator = tantivy::snippet::SnippetGenerator::create(
            &self.reader.searcher(),
            query,
            self.fields.content,
        )
        .ok()?;
        snippet_generator.set_max_num_chars(200);
        let snippet = snippet_generator.snippet_from_doc(doc);
        Some(snippet.to_html())
    }
    /// Updates a document and records its content-policy state.
    ///
    /// `content_state` distinguishes files intentionally indexed by
    /// filename only from files whose content extraction was attempted but
    /// unavailable, preventing repeated parsing of corrupt files while still
    /// reprocessing files when format settings change.
    pub fn update_document_with_content_state(
        &self,
        document: &Document,
        content_state: i32,
    ) -> Result<()> {
        let tantivy_doc = document_to_tantivy(document, &self.fields);
        let path_term =
            tantivy::Term::from_field_text(self.fields.path, &document.path.to_string_lossy());
        self.writer_mut().delete_term(path_term);
        self.writer_mut()
            .add_document(tantivy_doc)
            .map_err(|e| GlintIndexError::Index(format!("failed to update document: {e}")))?;

        // Buffer metadata for batch flush
        self.buffer_metadata(document, content_state);

        Ok(())
    }
}

impl IndexService {
    /// Clears every document and verifies obsolete index files are reclaimed.
    ///
    /// Existing merge/worker threads are drained by consuming the writer
    /// before a fresh writer clears the index. This removes lingering
    /// `SegmentMeta` references that otherwise make Tantivy's garbage
    /// collector retain old segment files. All work happens while the
    /// caller holds the exclusive `IndexService` mutex.
    pub fn clear_and_reclaim(&self) -> Result<()> {
        let before_size = self.calculate_index_size().unwrap_or(0);
        let previous_writer = unsafe { (*self.writer.get()).take() }
            .ok_or_else(|| GlintIndexError::Index("index writer already taken".to_string()))?;
        let drain_result = previous_writer.wait_merging_threads();
        if let Err(err) = &drain_result {
            tracing::warn!(
                target: "glintindex::index",
                error = %err,
                "failed while draining index writer before clear"
            );
        }

        let fresh_writer = self.index.writer(DEFAULT_WRITER_HEAP)?;
        // SAFETY: access is serialized by the outer IndexService mutex.
        unsafe {
            *self.writer.get() = Some(fresh_writer);
        }

        self.writer_mut()
            .delete_all_documents()
            .map_err(|err| GlintIndexError::Index(format!("failed to clear index: {err}")))?;
        self.writer_mut().commit()?;
        self.reader.reload()?;

        let reclaim_result = self.reclaim_obsolete_segment_files();
        let metadata_result = self.clear_metadata_store();

        tracing::info!(
            target: "glintindex::index",
            size_before = before_size,
            size_after = self.calculate_index_size().unwrap_or(0),
            reclaim_ok = reclaim_result.is_ok(),
            metadata_ok = metadata_result.is_ok(),
            "cleared index and reclaimed storage"
        );

        reclaim_result?;
        metadata_result?;
        drain_result?;
        Ok(())
    }

    fn reclaim_obsolete_segment_files(&self) -> Result<()> {
        for attempt in 0..2 {
            let collection = self
                .writer_mut()
                .garbage_collect_files()
                .wait()
                .map_err(|err| {
                    GlintIndexError::Index(format!("failed to reclaim index files: {err}"))
                })?;
            let remaining = self.count_segment_files()?;
            tracing::info!(
                target: "glintindex::index",
                attempt,
                deleted = collection.deleted_files.len(),
                failed = collection.failed_to_delete_files.len(),
                remaining,
                "index segment garbage collection completed"
            );
            if remaining == 0 {
                return Ok(());
            }
        }

        let remaining = self.count_segment_files()?;
        Err(GlintIndexError::Index(format!(
            "index was cleared but {remaining} obsolete segment files remain on disk"
        )))
    }

    fn count_segment_files(&self) -> Result<usize> {
        let mut count = 0;
        for entry in std::fs::read_dir(&self.index_path)? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            let is_segment = entry
                .path()
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    matches!(
                        extension,
                        "store" | "temp" | "term" | "idx" | "pos" | "fast" | "fieldnorm" | "del"
                    )
                });
            if is_segment {
                count += 1;
            }
        }
        Ok(count)
    }

    fn clear_metadata_store(&self) -> Result<()> {
        if let Some(repo) = &self.metadata {
            let guard = repo.lock().map_err(|err| {
                GlintIndexError::Metadata(format!("metadata lock poisoned: {err}"))
            })?;
            guard.clear()?;
        }
        Ok(())
    }
}

impl DocumentIndexer for IndexService {
    fn add_document(&self, document: &Document) -> Result<()> {
        let tantivy_doc = document_to_tantivy(document, &self.fields);
        self.writer_mut()
            .add_document(tantivy_doc)
            .map_err(|e| GlintIndexError::Index(format!("failed to add document: {e}")))?;
        Ok(())
    }

    fn update_document(&self, document: &Document) -> Result<()> {
        let state = if document.is_metadata_only {
            CONTENT_STATE_UNAVAILABLE
        } else {
            CONTENT_STATE_INDEXED
        };
        self.update_document_with_content_state(document, state)
    }

    fn remove_document(&self, path: &Path) -> Result<()> {
        let path_term = tantivy::Term::from_field_text(self.fields.path, &path.to_string_lossy());
        self.writer_mut().delete_term(path_term);

        // Remove metadata record
        if let Some(ref repo) = self.metadata
            && let Ok(guard) = repo.lock()
        {
            let _ = guard.remove(&path.to_string_lossy());
        }

        Ok(())
    }

    fn rebuild(&self) -> Result<()> {
        self.clear_and_reclaim()
    }
}

impl SearchEngine for IndexService {
    fn search(&self, query: &SearchQuery) -> Result<SearchResponse> {
        self.search_inner(query)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    fn temp_index_service() -> (IndexService, tempfile::TempDir) {
        let tmp = tempfile::tempdir().unwrap();
        let service = IndexService::open_or_create(tmp.path()).unwrap();
        (service, tmp)
    }

    fn sample_document(name: &str, content: &str) -> Document {
        Document::new(
            PathBuf::from(format!("/home/user/{name}")),
            content.len() as u64,
            UNIX_EPOCH + Duration::from_secs(1700000000),
            content.to_string(),
        )
    }

    #[test]
    fn create_index() {
        let (service, _tmp) = temp_index_service();
        assert!(IndexService::index_exists(_tmp.path()));
        let stats = service.statistics().unwrap();
        assert_eq!(stats.indexed_documents, 0);
    }

    #[test]
    fn open_existing_index() {
        let tmp = tempfile::tempdir().unwrap();
        {
            let _service = IndexService::open_or_create(tmp.path()).unwrap();
        }
        let service = IndexService::open_or_create(tmp.path()).unwrap();
        assert!(IndexService::index_exists(tmp.path()));
        let _ = service;
    }

    #[test]
    fn add_document_and_search() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("readme.md", "Hello world from the readme");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        let response = service.search(&SearchQuery::new("readme")).unwrap();
        assert_eq!(response.results.len(), 1);
        assert_eq!(response.results[0].document.filename(), "readme.md");
    }

    #[test]
    fn search_content() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("notes.txt", "Rust is a systems programming language");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        let response = service
            .search(&SearchQuery::new("systems programming"))
            .unwrap();
        assert!(!response.results.is_empty());
        assert!(response.results[0].snippet.contains("systems"));
    }

    #[test]
    fn search_empty_query_returns_empty() {
        let (service, _tmp) = temp_index_service();
        let response = service.search(&SearchQuery::new("")).unwrap();
        assert!(response.is_empty());
    }

    #[test]
    fn search_no_matches() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("a.txt", "hello");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        let response = service.search(&SearchQuery::new("nonexistent")).unwrap();
        assert!(response.is_empty());
    }

    #[test]
    fn search_with_zero_limit_does_not_panic() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("a.txt", "hello world");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        // Direct struct construction bypasses every SearchQuery clamp;
        // the collector must still never see a zero limit.
        let query = SearchQuery {
            query: "hello".to_string(),
            offset: 0,
            limit: 0,
            fuzzy: true,
        };
        let response = service.search(&query).unwrap();
        assert!(response.is_empty(), "limit 0 requests an empty page");
    }

    #[test]
    fn search_unbalanced_quote_returns_error_not_panic() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("a.txt", "salsa recipe");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        let result = service.search(&SearchQuery::new("salsa\""));
        assert!(result.is_err(), "unbalanced quote fails to parse");
    }

    #[test]
    fn update_document() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("file.txt", "original content");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        let updated = sample_document("file.txt", "updated content");
        service.update_document(&updated).unwrap();
        service.commit().unwrap();

        let response = service.search(&SearchQuery::new("updated")).unwrap();
        assert_eq!(response.results.len(), 1);
        assert!(response.results[0].document.content.contains("updated"));

        let old_response = service.search(&SearchQuery::new("original")).unwrap();
        assert!(old_response.is_empty());
    }

    #[test]
    fn remove_document() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("delete_me.txt", "to be removed");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        service
            .remove_document(Path::new("/home/user/delete_me.txt"))
            .unwrap();
        service.commit().unwrap();

        let response = service.search(&SearchQuery::new("removed")).unwrap();
        assert!(response.is_empty());
    }

    #[test]
    fn multiple_documents_search() {
        let (service, _tmp) = temp_index_service();
        let docs = vec![
            sample_document("a.txt", "apple pie recipe"),
            sample_document("b.txt", "banana bread recipe"),
            sample_document("c.txt", "cherry jam recipe"),
        ];
        for doc in &docs {
            service.add_document(doc).unwrap();
        }
        service.commit().unwrap();

        let response = service.search(&SearchQuery::new("recipe")).unwrap();
        assert_eq!(response.results.len(), 3);
    }

    #[test]
    fn statistics_after_indexing() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("test.txt", "content");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        let stats = service.statistics().unwrap();
        assert_eq!(stats.indexed_documents, 1);
        assert!(stats.index_size_bytes > 0);
    }

    #[test]
    fn statistics_include_nested_index_files() {
        let (service, _tmp) = temp_index_service();
        let before = service.statistics().unwrap().index_size_bytes;
        let nested = service.index_path().join("nested");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join("segment.bin"), vec![0u8; 4096]).unwrap();

        let after = service.statistics().unwrap().index_size_bytes;
        assert_eq!(after, before + 4096);
    }

    #[test]
    fn rebuild_clears_index() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("a.txt", "some content");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        assert_eq!(service.statistics().unwrap().indexed_documents, 1);

        service.rebuild().unwrap();
        service.commit().unwrap();

        assert_eq!(service.statistics().unwrap().indexed_documents, 0);
    }

    #[test]
    fn rebuild_reclaims_obsolete_segment_files_and_shrinks_size() {
        let (service, tmp) = temp_index_service();
        // Commit in many batches so merge work can be in flight when clear
        // runs, matching a live incremental indexing session.
        for batch in 0..30 {
            for offset in 0..10 {
                let i = batch * 10 + offset;
                let content = format!(
                    "document-{i} {}",
                    "unique searchable contentPayload ".repeat(80)
                );
                let doc = sample_document(&format!("file_{i}.txt"), &content);
                service
                    .update_document_with_content_state(&doc, CONTENT_STATE_INDEXED)
                    .unwrap();
            }
            service.commit().unwrap();
        }
        service.flush_metadata_buffer().unwrap();
        service.reload_reader().unwrap();

        let is_segment_file = |path: &std::path::Path| {
            matches!(
                path.extension().and_then(|ext| ext.to_str()),
                Some("store" | "term" | "idx" | "pos" | "fast" | "fieldnorm" | "del")
            )
        };
        let segment_files = || {
            std::fs::read_dir(tmp.path())
                .unwrap()
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .filter(|path| is_segment_file(path))
                .collect::<Vec<_>>()
        };

        assert!(!segment_files().is_empty());
        let before = service.statistics().unwrap().index_size_bytes;

        service.rebuild().unwrap();

        assert!(
            segment_files().is_empty(),
            "obsolete segment files remain after clear: {:?}",
            segment_files()
        );
        assert_eq!(service.statistics().unwrap().indexed_documents, 0);
        let after = service.statistics().unwrap().index_size_bytes;
        assert!(
            after < before,
            "index size did not shrink: before={before}, after={after}"
        );
    }

    #[test]
    fn clear_reclaims_files_with_old_searcher_handle() {
        let (service, tmp) = temp_index_service();
        let doc = sample_document("held.txt", &"held searcher ".repeat(2000));
        service
            .update_document_with_content_state(&doc, CONTENT_STATE_INDEXED)
            .unwrap();
        service.flush_metadata_buffer().unwrap();
        service.commit().unwrap();

        let old_searcher = service.reader.searcher();
        service
            .rebuild()
            .expect("clear reclaims obsolete files even if an old searcher handle exists");
        assert_eq!(service.statistics().unwrap().indexed_documents, 0);

        let segments = std::fs::read_dir(tmp.path())
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                matches!(
                    entry.path().extension().and_then(|ext| ext.to_str()),
                    Some("store" | "term" | "idx" | "pos" | "fast" | "fieldnorm" | "del")
                )
            })
            .count();
        assert_eq!(segments, 0);
        drop(old_searcher);
    }

    #[test]
    fn index_exists_returns_false_for_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let missing = tmp.path().join("nonexistent");
        assert!(!IndexService::index_exists(&missing));
    }

    #[test]
    fn snippet_generation() {
        let (service, _tmp) = temp_index_service();
        let long_content = "The quick brown fox jumps over the lazy dog. \
            This is a longer sentence designed to test snippet generation \
            and ensure that we get a meaningful excerpt from the document.";
        let doc = sample_document("animal.txt", long_content);
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        let response = service.search(&SearchQuery::new("fox")).unwrap();
        assert_eq!(response.results.len(), 1);
        assert!(!response.results[0].snippet.is_empty());
        assert!(response.results[0].snippet.contains("fox"));
    }

    // ── Prefix search tests ─────────────────────────────────────

    #[test]
    fn prefix_search_filename() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("Sergei_Report.pdf", "Annual report");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        // Prefix query should match the filename
        let response = service.search(&SearchQuery::new("serg")).unwrap();
        assert_eq!(response.results.len(), 1);
        assert_eq!(response.results[0].document.filename(), "Sergei_Report.pdf");
    }

    #[test]
    fn prefix_search_content() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("report.txt", "Sergei filed the invoice");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        // Prefix query should match content
        let response = service.search(&SearchQuery::new("serg")).unwrap();
        assert_eq!(response.results.len(), 1);
        assert!(response.results[0].document.content.contains("Sergei"));
    }

    #[test]
    fn prefix_search_three_char_threshold() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("Sergei.txt", "content");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        // 1-char: exact only (no prefix)
        let response = service.search(&SearchQuery::new("s")).unwrap();
        assert!(response.is_empty()); // "s" doesn't match "Sergei" exactly

        // 2-char: exact only (no prefix)
        let response = service.search(&SearchQuery::new("se")).unwrap();
        assert!(response.is_empty()); // "se" doesn't match "Sergei" exactly

        // 3-char: exact + prefix
        let response = service.search(&SearchQuery::new("ser")).unwrap();
        assert_eq!(response.results.len(), 1); // prefix matches "Sergei"
    }

    #[test]
    fn prefix_search_exact_still_works() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("readme.md", "Hello world from the readme");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        let response = service.search(&SearchQuery::new("readme")).unwrap();
        assert_eq!(response.results.len(), 1);
        assert_eq!(response.results[0].document.filename(), "readme.md");
    }

    #[test]
    fn prefix_search_case_insensitive() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("Sergei.txt", "content");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        // Uppercase prefix should also match
        let response = service.search(&SearchQuery::new("SERG")).unwrap();
        assert_eq!(response.results.len(), 1);
    }

    #[test]
    fn prefix_search_multi_word() {
        let (service, _tmp) = temp_index_service();
        let doc1 = sample_document("Sergei_Invoice.pdf", "Invoice details");
        let doc2 = sample_document("report.txt", "Sergei's report");
        service.add_document(&doc1).unwrap();
        service.add_document(&doc2).unwrap();
        service.commit().unwrap();

        // Multi-word query: "ser inv" should match both
        let response = service.search(&SearchQuery::new("ser inv")).unwrap();
        assert!(!response.is_empty());
    }

    #[test]
    fn prefix_search_no_matches() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("test.txt", "hello");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        let response = service.search(&SearchQuery::new("xyz")).unwrap();
        assert!(response.is_empty());
    }

    #[test]
    fn prefix_search_exact_ranks_above_prefix() {
        let (service, _tmp) = temp_index_service();
        let doc1 = sample_document("report.txt", "sergei invoice");
        let doc2 = sample_document("Sergei.txt", "other content");
        service.add_document(&doc1).unwrap();
        service.add_document(&doc2).unwrap();
        service.commit().unwrap();

        // "sergei" should match both documents
        let response = service.search(&SearchQuery::new("sergei")).unwrap();
        assert_eq!(response.results.len(), 2);
        // Both documents should be found (exact match on filename + prefix match on content)
        let filenames: Vec<&str> = response
            .results
            .iter()
            .map(|r| r.document.filename())
            .collect();
        assert!(filenames.contains(&"report.txt"));
        assert!(filenames.contains(&"Sergei.txt"));
    }

    #[test]
    fn prefix_search_single_char_no_prefix() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("test.txt", "hello");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        // Single char should only do exact search, not prefix
        let response = service.search(&SearchQuery::new("h")).unwrap();
        assert!(response.is_empty()); // "h" doesn't match "hello" exactly
    }

    #[test]
    fn prefix_search_two_char_no_prefix() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("test.txt", "hello world");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        // Two chars should only do exact search, not prefix
        let response = service.search(&SearchQuery::new("he")).unwrap();
        assert!(response.is_empty()); // "he" doesn't match "hello" exactly
    }

    #[test]
    fn fuzzy_search_finds_typo_in_content() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("main.rs", "programming is fun");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        // "progamming" (missing 'r') should find "programming"
        let response = service.search(&SearchQuery::new("progamming")).unwrap();
        assert_eq!(response.results.len(), 1);
    }

    #[test]
    fn fuzzy_search_finds_typo_in_filename() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("programming.txt", "content");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        // "progamming" should match filename "programming.txt"
        let response = service.search(&SearchQuery::new("progamming")).unwrap();
        assert_eq!(response.results.len(), 1);
        assert_eq!(response.results[0].document.filename(), "programming.txt");
    }

    #[test]
    fn fuzzy_search_distance_2_returns_empty() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("main.rs", "programming is fun");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        // "progammming" (two extra 'm's) is distance 2 — should not match
        let response = service.search(&SearchQuery::new("progammming")).unwrap();
        assert!(response.is_empty());
    }

    #[test]
    fn fuzzy_prefix_finds_typo() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("config.toml", "settings configuration");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        // "setings" (missing 't') should prefix-match "settings"
        let response = service.search(&SearchQuery::new("setings")).unwrap();
        assert!(!response.results.is_empty());
    }

    #[test]
    fn fuzzy_search_short_tokens_skipped() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("a.txt", "a b c");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        // "ab" is < 3 chars — should not trigger fuzzy, just exact
        let response = service.search(&SearchQuery::new("ab")).unwrap();
        assert!(response.is_empty());
    }

    #[test]
    fn fuzzy_off_rejects_typo() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("main.rs", "programming is fun");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        // With fuzzy off, "progamming" must not distance-1-match
        // "programming" — nor dist-0 prefix-match it.
        let query = SearchQuery::new("progamming").with_fuzzy(false);
        assert!(service.search(&query).unwrap().is_empty());
    }

    #[test]
    fn fuzzy_off_keeps_prefix_matching() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("main.rs", "programming is fun");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        // "progra" is absent and >= 5 chars — fuzzy off degrades the
        // prefix to distance 0, which still finds "programming".
        let query = SearchQuery::new("progra").with_fuzzy(false);
        assert_eq!(service.search(&query).unwrap().results.len(), 1);

        // Short partial words keep working too.
        let query = SearchQuery::new("prog").with_fuzzy(false);
        assert_eq!(service.search(&query).unwrap().results.len(), 1);
    }

    #[test]
    fn fuzzy_off_finds_exact_match() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("main.rs", "programming is fun");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        let query = SearchQuery::new("programming").with_fuzzy(false);
        assert_eq!(service.search(&query).unwrap().results.len(), 1);
    }

    #[test]
    fn fuzzy_off_rejects_fuzzy_prefix_typo() {
        let (service, _tmp) = temp_index_service();
        let doc = sample_document("config.toml", "settings configuration");
        service.add_document(&doc).unwrap();
        service.commit().unwrap();

        // "setings" (missing 't') prefix-matches "settings" only via
        // distance 1 — with fuzzy off it must come back empty.
        let query = SearchQuery::new("setings").with_fuzzy(false);
        assert!(service.search(&query).unwrap().is_empty());
    }

    #[test]
    fn fuzzy_search_empty_index() {
        let (service, _tmp) = temp_index_service();
        let response = service.search(&SearchQuery::new("programming")).unwrap();
        assert!(response.is_empty());
    }

    #[test]
    fn fuzzy_and_exact_results_combined() {
        let (service, _tmp) = temp_index_service();
        let doc1 = sample_document("exact.txt", "exact match");
        let doc2 = sample_document("fuzzy.txt", "programming here");
        service.add_document(&doc1).unwrap();
        service.add_document(&doc2).unwrap();
        service.commit().unwrap();

        // "progamming" should find "programming" via fuzzy
        let response = service.search(&SearchQuery::new("progamming")).unwrap();
        assert!(!response.results.is_empty());
    }

    #[test]
    fn fuzzy_suppressed_when_exact_term_exists() {
        let (service, _tmp) = temp_index_service();
        // "salsa" plus distance-1 neighbors that previously matched
        // via the whole-word fuzzy query.
        let doc1 = sample_document("mexican.txt", "salsa recipe with tomatoes");
        let doc2 = sample_document("craft.txt", "balsa wood model airplane");
        let doc3 = sample_document("shopping.txt", "summer sale and discounts");
        service.add_document(&doc1).unwrap();
        service.add_document(&doc2).unwrap();
        service.add_document(&doc3).unwrap();
        service.commit().unwrap();

        let response = service.search(&SearchQuery::new("salsa")).unwrap();
        assert_eq!(
            response.results.len(),
            1,
            "exact match must not be supplemented by fuzzy neighbors"
        );
        assert_eq!(response.total, 1, "total must not count fuzzy neighbors");
        assert_eq!(response.results[0].document.filename(), "mexican.txt");
    }

    #[test]
    fn prefix_suppressed_when_exact_term_exists() {
        let (service, _tmp) = temp_index_service();
        // doc2's content has "readmefiles" — a distance-0 prefix of
        // "readme" that the fuzzy prefix query used to match.
        let doc1 = sample_document("notes.txt", "readme contents here");
        let doc2 = sample_document("extra.txt", "readmefiles documentation");
        service.add_document(&doc1).unwrap();
        service.add_document(&doc2).unwrap();
        service.commit().unwrap();

        // "readme" exists exactly in the content field — the fuzzy
        // prefix must not also pull in "readmefiles".
        let response = service.search(&SearchQuery::new("readme")).unwrap();
        assert_eq!(response.results.len(), 1);
        assert_eq!(response.results[0].document.filename(), "notes.txt");
    }

    #[test]
    fn fuzzy_applies_only_to_missing_tokens() {
        let (service, _tmp) = temp_index_service();
        let doc1 = sample_document("salsa.txt", "salsa ingredient list");
        let doc2 = sample_document("recipe.txt", "recipe instructions");
        service.add_document(&doc1).unwrap();
        service.add_document(&doc2).unwrap();
        service.commit().unwrap();

        // "salsa" exists exactly (gated); "recip" is absent, so its
        // prefix query still reaches "recipe" — typo tolerance is
        // preserved per token.
        let response = service.search(&SearchQuery::new("salsa recip")).unwrap();
        let filenames: Vec<&str> = response
            .results
            .iter()
            .map(|r| r.document.filename())
            .collect();
        assert!(filenames.contains(&"salsa.txt"));
        assert!(
            filenames.contains(&"recipe.txt"),
            "missing token 'recip' should still prefix-match 'recipe'"
        );
    }

    #[test]
    fn short_prefix_stays_exact() {
        let (service, _tmp) = temp_index_service();
        let doc1 = sample_document("mexican.txt", "salsa recipe with tomatoes");
        let doc2 = sample_document("craft.txt", "balsa wood model airplane");
        let doc3 = sample_document("shopping.txt", "sale and salted snacks");
        service.add_document(&doc1).unwrap();
        service.add_document(&doc2).unwrap();
        service.add_document(&doc3).unwrap();
        service.commit().unwrap();

        // While typing "sals", only true starts-with matches count:
        // "salsa" yes; "balsa" (infix), "sale"/"salt" (distance-1
        // neighbors) no.
        let response = service.search(&SearchQuery::new("sals")).unwrap();
        assert_eq!(
            response.results.len(),
            1,
            "short prefixes must not pull in distance-1 fuzzy neighbors"
        );
        assert_eq!(response.total, 1);
        assert_eq!(response.results[0].document.filename(), "mexican.txt");
    }

    #[test]
    fn short_typing_prefix_still_finds_longer_tokens() {
        let (service, _tmp) = temp_index_service();
        let doc1 = sample_document("mexican.txt", "salsa recipe with tomatoes");
        let doc2 = sample_document("notes.txt", "sergei report invoice");
        service.add_document(&doc1).unwrap();
        service.add_document(&doc2).unwrap();
        service.commit().unwrap();

        // As-you-type prefix matching must keep working: "sal" finds
        // "salsa" via a pure starts-with clause.
        let response = service.search(&SearchQuery::new("sal")).unwrap();
        assert_eq!(response.results.len(), 1);
        assert_eq!(response.results[0].document.filename(), "mexican.txt");
    }
}
