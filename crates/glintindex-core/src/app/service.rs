use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::config::ExtensionSelection;
use crate::config::{AppConfig, AppPaths, loader, validate_enabled_overlap};
use crate::error::{GlintIndexError, Result};
use crate::index::IndexService;
use crate::model::{IndexedFolder, SearchQuery, SearchResponse};
use crate::scanner::{FilesystemScanner, NoopReporter, ProgressReporter, ScannerStatistics};
use crate::tasks::{JobId, JobStatus, Progress, TaskManager};
use crate::watcher::FileWatcher;

use super::statistics::ApplicationStatistics;

/// Status information about the filesystem watcher.
///
/// Provides a snapshot of the watcher's current state, including
/// whether it is running and which directories are being monitored.
///
/// # Examples
///
/// ```
/// use glintindex_core::app::WatcherStatus;
///
/// let status = WatcherStatus::new(false, vec![]);
/// assert!(!status.is_running);
/// assert!(status.watched_dirs.is_empty());
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatcherStatus {
    /// Whether the watcher is currently running.
    pub is_running: bool,
    /// Directories currently being monitored.
    pub watched_dirs: Vec<PathBuf>,
}

impl WatcherStatus {
    /// Creates a new `WatcherStatus` with the given values.
    pub fn new(is_running: bool, watched_dirs: Vec<PathBuf>) -> Self {
        Self {
            is_running,
            watched_dirs,
        }
    }
}

/// High-level application service that coordinates configuration, indexing,
/// scanning, searching, and filesystem watching.
///
/// `ApplicationService` is the main entry point for the application layer.
/// It hides internal subsystem details (Tantivy index, walkdir scanning,
/// filesystem notifications) from future GUI and CLI implementations,
/// providing a clean facade over the core functionality.
///
/// The service owns its configuration and index, and creates scanners
/// and watchers on-the-fly for their respective operations.
///
/// # Examples
///
/// ```no_run
/// use std::path::Path;
/// use glintindex_core::app::ApplicationService;
///
/// let mut service = ApplicationService::with_config_path(Path::new("index.toml")).unwrap();
/// let results = service.search(&glintindex_core::SearchQuery::new("hello")).unwrap();
/// ```
pub struct ApplicationService {
    config: AppConfig,
    config_path: Option<PathBuf>,
    index_service: Arc<Mutex<IndexService>>,
    index_path: PathBuf,
    watcher: Option<FileWatcher>,
    task_manager: TaskManager,
}

impl ApplicationService {
    /// Creates a new application service from an existing configuration.
    ///
    /// Initializes the search index at the path specified in `config`.
    /// If the index does not yet exist, it is created.
    ///
    /// # Errors
    ///
    /// Returns an error if the index cannot be opened or created.
    pub fn new(config: AppConfig) -> Result<Self> {
        let index_service = IndexService::open_or_create(&config.index_directory)?;
        let index_path = index_service.index_path().to_path_buf();
        let index_service = Arc::new(Mutex::new(index_service));
        let task_manager = TaskManager::new(index_service.clone());
        Ok(Self {
            config,
            config_path: None,
            index_service,
            index_path,
            watcher: None,
            task_manager,
        })
    }

    /// Creates a new application service using the default platform
    /// configuration file path.
    ///
    /// This is the primary constructor for both CLI and GUI entry points.
    /// It loads (or creates) the configuration file at the default
    /// platform-specific location via [`AppPaths`].
    ///
    /// # Errors
    ///
    /// Returns an error if the configuration file exists but cannot be
    /// parsed, or if the index cannot be opened or created.
    pub fn with_default_config() -> Result<Self> {
        let paths = AppPaths::new();
        paths.ensure_directories()?;
        Self::with_config_path(&paths.config_file())
    }

    /// Loads configuration from the given TOML file path and initializes
    /// the application service.
    ///
    /// If the configuration file does not exist, default settings are used.
    ///
    /// # Errors
    ///
    /// Returns an error if the configuration file exists but cannot be
    /// parsed, or if the index cannot be opened or created.
    pub fn with_config_path(config_path: &Path) -> Result<Self> {
        let config = loader::load(config_path)?;
        let index_service = IndexService::open_or_create(&config.index_directory)?;
        let index_path = index_service.index_path().to_path_buf();
        let index_service = Arc::new(Mutex::new(index_service));
        let task_manager = TaskManager::new(index_service.clone());
        Ok(Self {
            config,
            config_path: Some(config_path.to_path_buf()),
            index_service,
            index_path,
            watcher: None,
            task_manager,
        })
    }

    /// Indexes a single folder, scanning it for supported files and adding
    /// them to the search index.
    ///
    /// Uses the ignore patterns from the application configuration.
    /// Individual file errors are recovered from — one bad file does not
    /// stop the scan.
    ///
    /// # Errors
    ///
    /// Returns an error only if the root directory cannot be read or the
    /// index cannot accept documents.
    pub fn index_folder(&self, folder: &Path) -> Result<ScannerStatistics> {
        self.index_folder_with_progress(folder, &NoopReporter)
    }

    /// Indexes a single folder with progress reporting.
    ///
    /// The reporter is called during file processing to provide
    /// real-time progress feedback.
    pub fn index_folder_with_progress(
        &self,
        folder: &Path,
        reporter: &dyn ProgressReporter,
    ) -> Result<ScannerStatistics> {
        tracing::debug!(
            target: "glintindex::index",
            operation = "index",
            path = %folder.display(),
            "indexing folder started"
        );

        let service = self
            .index_service
            .lock()
            .map_err(|e| GlintIndexError::Other(format!("index service lock poisoned: {e}")))?;
        let scanner =
            FilesystemScanner::with_custom_ignores(&service, &self.config.ignored_folders)
                .with_extensions(&self.config.indexed_extensions)
                .with_progress(reporter)
                .with_commit_interval(self.config.commit_interval)
                .with_max_file_size(self.config.indexing.max_file_size_mb * 1024 * 1024)
                .with_parser_timeout(self.config.indexing.parser_timeout_secs)
                .with_image_metadata(self.config.indexing.extract_image_metadata);
        let stats = scanner.scan_directory(folder)?;

        tracing::debug!(
            target: "glintindex::index",
            operation = "index",
            path = %folder.display(),
            files_indexed = stats.files_indexed,
            files_reindexed = stats.files_reindexed,
            files_skipped = stats.files_skipped,
            files_failed = stats.files_failed,
            parser_errors = stats.parser_errors,
            parser_panics = stats.parser_panics,
            commits = stats.commits,
            "indexing folder completed"
        );

        Ok(stats)
    }

    /// Indexes all enabled folders from the application configuration.
    ///
    /// Returns a vector of per-folder statistics, one entry per enabled
    /// folder that was scanned.
    ///
    /// # Errors
    ///
    /// Returns an error if any folder cannot be scanned or the index
    /// cannot accept documents.
    pub fn index_all(&self) -> Result<Vec<ScannerStatistics>> {
        self.index_all_with_progress(&NoopReporter)
    }

    /// Indexes all enabled folders with progress reporting.
    ///
    /// The reporter is called during file processing to provide
    /// real-time progress feedback.
    pub fn index_all_with_progress(
        &self,
        reporter: &dyn ProgressReporter,
    ) -> Result<Vec<ScannerStatistics>> {
        let folders = self.config.effective_enabled_folders();
        let enabled_count = folders.len();
        tracing::debug!(
            target: "glintindex::index",
            operation = "index",
            folders = enabled_count,
            "indexing all folders started"
        );

        let service = self
            .index_service
            .lock()
            .map_err(|e| GlintIndexError::Other(format!("index service lock poisoned: {e}")))?;
        let scanner =
            FilesystemScanner::with_custom_ignores(&service, &self.config.ignored_folders)
                .with_extensions(&self.config.indexed_extensions)
                .with_progress(reporter)
                .with_commit_interval(self.config.commit_interval)
                .with_max_file_size(self.config.indexing.max_file_size_mb * 1024 * 1024)
                .with_parser_timeout(self.config.indexing.parser_timeout_secs)
                .with_image_metadata(self.config.indexing.extract_image_metadata);
        let stats = scanner.scan_directories(&folders)?;

        tracing::debug!(
            target: "glintindex::index",
            operation = "index",
            folders = enabled_count,
            files_indexed = stats.files_indexed,
            files_reindexed = stats.files_reindexed,
            files_skipped = stats.files_skipped,
            files_failed = stats.files_failed,
            parser_errors = stats.parser_errors,
            parser_panics = stats.parser_panics,
            commits = stats.commits,
            "indexing all folders completed"
        );

        Ok(vec![stats])
    }

    /// Executes a search query against the index and returns matching results.
    ///
    /// Delegates to the underlying search engine. Results are ordered by
    /// relevance score (highest first).
    ///
    /// # Errors
    ///
    /// Returns an error if the query cannot be parsed or the search fails.
    pub fn search(&self, query: &SearchQuery) -> Result<SearchResponse> {
        use crate::traits::SearchEngine;
        let service = self
            .index_service
            .lock()
            .map_err(|e| GlintIndexError::Other(format!("index service lock poisoned: {e}")))?;
        service.search(query)
    }

    /// Rebuilds the entire search index from scratch.
    ///
    /// All existing index data is discarded. After calling this method,
    /// the index will be empty until documents are re-indexed.
    ///
    /// # Errors
    ///
    /// Returns an error if the index cannot be rebuilt.
    pub fn rebuild_index(&self) -> Result<()> {
        use crate::traits::DocumentIndexer;

        tracing::debug!(
            target: "glintindex::index",
            operation = "rebuild",
            "rebuild started"
        );

        let service = self
            .index_service
            .lock()
            .map_err(|e| GlintIndexError::Other(format!("index service lock poisoned: {e}")))?;
        service.rebuild()?;
        service.commit()?;
        service.reload_reader()?;

        tracing::debug!(
            target: "glintindex::index",
            operation = "rebuild",
            "rebuild completed"
        );

        Ok(())
    }

    /// Returns application-level statistics combining index and folder
    /// information.
    ///
    /// The statistics include the number of indexed documents, the number
    /// of configured indexed folders, and the last indexing result (if any).
    ///
    /// # Errors
    ///
    /// Returns an error if index statistics cannot be retrieved.
    pub fn statistics(&self) -> Result<ApplicationStatistics> {
        let service = self
            .index_service
            .lock()
            .map_err(|e| GlintIndexError::Other(format!("index service lock poisoned: {e}")))?;
        let index_stats = service.statistics()?;
        Ok(ApplicationStatistics::new(
            index_stats.indexed_documents,
            self.config.indexed_folders.len() as u64,
        )
        .with_index_size_bytes(index_stats.index_size_bytes))
    }

    /// Clears all indexed documents from the search index.
    ///
    /// Preserves the index structure, configuration, and indexed folders.
    /// After calling this method, the index will be empty.
    ///
    /// # Errors
    ///
    /// Returns an error if the index cannot be cleared or committed.
    pub fn clear_index(&self) -> Result<()> {
        use crate::traits::DocumentIndexer;
        let service = self
            .index_service
            .lock()
            .map_err(|e| GlintIndexError::Other(format!("index service lock poisoned: {e}")))?;
        service.rebuild()?;
        service.commit()?;
        service.reload_reader()?;
        Ok(())
    }

    /// Starts watching all enabled configured folders for filesystem changes.
    ///
    /// When files are created, modified, or deleted in watched directories,
    /// the search index is automatically and incrementally updated.
    ///
    /// If the watcher is already running, this method is a no-op and
    /// returns `Ok(())`.
    ///
    /// # Errors
    ///
    /// Returns an error if the watcher cannot be created or started.
    pub fn start_watching(&mut self) -> Result<()> {
        if self.watcher.is_some() {
            return Ok(());
        }

        let folders = self.config.effective_enabled_folders();
        let folder_count = folders.len();
        tracing::debug!(
            target: "glintindex::watcher",
            operation = "watcher",
            folders = folder_count,
            "watcher started"
        );

        let mut watcher = FileWatcher::with_custom_ignores(
            self.index_service.clone(),
            &self.config.ignored_folders,
        )?
        .with_extensions(&self.config.indexed_extensions)
        .with_image_metadata(self.config.indexing.extract_image_metadata)
        .with_max_file_size(self.config.indexing.max_file_size_mb * 1024 * 1024);

        for folder in &folders {
            watcher.watch_dir(folder)?;
        }

        watcher.start()?;
        self.watcher = Some(watcher);
        Ok(())
    }

    /// Stops watching all configured folders for filesystem changes.
    ///
    /// The watcher is fully shut down and removed. To resume watching,
    /// call [`start_watching`](Self::start_watching) again.
    ///
    /// If the watcher is not running, this method is a no-op and
    /// returns `Ok(())`.
    ///
    /// # Errors
    ///
    /// Returns an error if the watcher cannot be stopped.
    pub fn stop_watching(&mut self) -> Result<()> {
        if let Some(mut watcher) = self.watcher.take() {
            watcher.stop()?;
            tracing::debug!(
                target: "glintindex::watcher",
                operation = "watcher",
                "watcher stopped"
            );
        }
        Ok(())
    }

    /// Returns the current status of the filesystem watcher.
    ///
    /// Provides information about whether the watcher is running and
    /// which directories are being monitored.
    pub fn watcher_status(&self) -> WatcherStatus {
        match &self.watcher {
            Some(watcher) => {
                WatcherStatus::new(watcher.is_running(), watcher.watched_dirs().to_vec())
            }
            None => WatcherStatus::new(false, vec![]),
        }
    }

    /// Adds a folder to the indexed folders configuration.
    ///
    /// The path is canonicalized to an absolute path. If the folder
    /// is already configured, returns an error.
    ///
    /// # Errors
    ///
    /// Returns an error if the path cannot be resolved or is already configured.
    pub fn add_folder(&mut self, path: &Path) -> Result<()> {
        let resolved = path
            .canonicalize()
            .map_err(|e| GlintIndexError::InvalidInput(format!("cannot resolve path: {e}")))?;

        if self
            .config
            .indexed_folders
            .iter()
            .any(|f| f.path == resolved)
        {
            return Err(GlintIndexError::InvalidInput(format!(
                "folder already configured: {}",
                resolved.display()
            )));
        }

        if let Err(message) = validate_enabled_overlap(&self.config.indexed_folders, &resolved) {
            return Err(GlintIndexError::InvalidInput(message));
        }

        self.config
            .indexed_folders
            .push(IndexedFolder::enabled(resolved));
        self.save_config()?;
        Ok(())
    }

    /// Removes a folder from the indexed folders configuration.
    ///
    /// The path is canonicalized before comparison. If the folder
    /// is not configured, returns an error. Does not modify the
    /// existing search index.
    ///
    /// # Errors
    ///
    /// Returns an error if the path cannot be resolved or is not configured.
    pub fn remove_folder(&mut self, path: &Path) -> Result<()> {
        let resolved = path
            .canonicalize()
            .map_err(|e| GlintIndexError::InvalidInput(format!("cannot resolve path: {e}")))?;

        let before = self.config.indexed_folders.len();
        self.config.indexed_folders.retain(|f| f.path != resolved);

        if self.config.indexed_folders.len() == before {
            return Err(GlintIndexError::InvalidInput(format!(
                "folder not configured: {}",
                resolved.display()
            )));
        }

        self.save_config()?;
        Ok(())
    }

    /// Enables a folder in the indexed folders configuration.
    ///
    /// The path is canonicalized before comparison. If the folder
    /// is not configured, returns an error. Does not trigger indexing.
    ///
    /// # Errors
    ///
    /// Returns an error if the path cannot be resolved or is not configured.
    pub fn enable_folder(&mut self, path: &Path) -> Result<()> {
        let resolved = path
            .canonicalize()
            .map_err(|e| GlintIndexError::InvalidInput(format!("cannot resolve path: {e}")))?;

        let already_enabled = self
            .config
            .indexed_folders
            .iter()
            .find(|f| f.path == resolved)
            .ok_or_else(|| {
                GlintIndexError::InvalidInput(format!(
                    "folder not configured: {}",
                    resolved.display()
                ))
            })?
            .enabled;
        if already_enabled {
            return Ok(());
        }

        if let Err(message) = validate_enabled_overlap(&self.config.indexed_folders, &resolved) {
            return Err(GlintIndexError::InvalidInput(message));
        }

        let folder = self
            .config
            .indexed_folders
            .iter_mut()
            .find(|f| f.path == resolved)
            .expect("folder existence checked above");
        folder.enabled = true;
        self.save_config()?;
        Ok(())
    }

    /// Disables a folder in the indexed folders configuration.
    ///
    /// The path is canonicalized before comparison. If the folder
    /// is not configured, returns an error. Does not remove indexed
    /// documents from the search index.
    ///
    /// # Errors
    ///
    /// Returns an error if the path cannot be resolved or is not configured.
    pub fn disable_folder(&mut self, path: &Path) -> Result<()> {
        let resolved = path
            .canonicalize()
            .map_err(|e| GlintIndexError::InvalidInput(format!("cannot resolve path: {e}")))?;

        let folder = self
            .config
            .indexed_folders
            .iter_mut()
            .find(|f| f.path == resolved)
            .ok_or_else(|| {
                GlintIndexError::InvalidInput(format!(
                    "folder not configured: {}",
                    resolved.display()
                ))
            })?;

        folder.enabled = false;
        self.save_config()?;
        Ok(())
    }

    /// Saves the current configuration to disk.
    ///
    /// # Errors
    ///
    /// Returns an error if no config path is set or if the save fails.
    fn save_config(&self) -> Result<()> {
        let config_path = self
            .config_path
            .as_ref()
            .ok_or_else(|| GlintIndexError::Config("no configuration file path set".into()))?;
        loader::save(config_path, &self.config)
    }

    /// Returns a reference to the application configuration.
    pub fn config(&self) -> &AppConfig {
        &self.config
    }

    /// Returns a clone of the shared index service handle.
    ///
    /// This is used by the GUI to run searches on background threads
    /// without blocking the UI event loop. The returned
    /// `Arc<Mutex<IndexService>>` can be cloned and moved into a
    /// `std::thread::spawn` closure.
    pub fn index_service_handle(&self) -> Arc<Mutex<IndexService>> {
        self.index_service.clone()
    }

    /// Returns references to all configured indexed folders.
    pub fn indexed_folders(&self) -> Vec<&IndexedFolder> {
        self.config.indexed_folders.iter().collect()
    }

    /// Returns references to only the enabled indexed folders.
    pub fn enabled_folders(&self) -> Vec<&IndexedFolder> {
        self.config.enabled_folders()
    }

    /// Returns whether at least one enabled indexed folder is configured.
    pub fn has_enabled_folders(&self) -> bool {
        !self.enabled_folders().is_empty()
    }

    /// Returns the path where the search index is stored.
    pub fn index_path(&self) -> &Path {
        &self.index_path
    }

    // ── Background Job Methods ──────────────────────────────────────

    /// Starts indexing all enabled folders on a background thread.
    ///
    /// Returns the job ID immediately. The actual indexing happens
    /// on a background thread. Use `job_status()` or
    /// `current_progress()` to monitor progress.
    ///
    /// Only one job may run at a time. Attempting to start a second
    /// job while one is already running returns an error.
    ///
    /// # Errors
    ///
    /// Returns an error if a job is already running.
    pub fn start_indexing(&self) -> Result<JobId> {
        self.task_manager.start_index_all(&self.config)
    }

    /// Starts clearing all indexed documents on a background thread.
    ///
    /// Shares the serialized task slot with indexing and rebuilding, so
    /// callers return immediately and never wait on the index mutex.
    ///
    /// # Errors
    ///
    /// Returns an error if a job is already running.
    pub fn start_clear(&self) -> Result<JobId> {
        self.task_manager.start_clear(&self.config)
    }

    /// Starts rebuilding the index on a background thread.
    ///
    /// Returns the job ID immediately. The actual rebuild happens
    /// on a background thread.
    ///
    /// Only one job may run at a time. Attempting to start a second
    /// job while one is already running returns an error.
    ///
    /// # Errors
    ///
    /// Returns an error if a job is already running.
    pub fn start_rebuild(&self) -> Result<JobId> {
        self.task_manager.start_rebuild(&self.config)
    }

    /// Returns the status of the current background job, if any.
    ///
    /// Returns `None` if no job has been started or the last job
    /// has been cleaned up.
    pub fn job_status(&self) -> Option<JobStatus> {
        self.task_manager.job_status()
    }

    /// Returns the current progress of the background job, if any.
    pub fn current_progress(&self) -> Option<Progress> {
        self.task_manager.current_progress()
    }

    /// Returns `true` if a background job is currently running.
    pub fn is_indexing(&self) -> bool {
        self.task_manager.is_running()
    }

    /// Returns a reference to the list of ignored folder names.
    ///
    /// These folder names are excluded from indexing operations.
    /// The default set includes `.git`, `.svn`, `.hg`, `node_modules`,
    /// `__pycache__`, and `.DS_Store`.
    pub fn ignored_folders(&self) -> &[String] {
        &self.config.ignored_folders
    }

    /// Returns the configured file extensions enabled for indexing.
    pub fn indexed_extensions(&self) -> &[String] {
        &self.config.indexed_extensions
    }

    /// Returns the file extensions supported by the compiled parsers.
    pub fn supported_extensions(&self) -> Vec<String> {
        crate::config::builtin_extensions()
    }

    /// Returns whether safe image metadata extraction is enabled.
    pub fn extract_image_metadata(&self) -> bool {
        self.config.indexing.extract_image_metadata
    }

    /// Enables or disables safe image metadata extraction and persists it.
    ///
    /// The change applies on the next indexing run; an active watcher is
    /// restarted with the new policy.
    pub fn set_extract_image_metadata(&mut self, enabled: bool) -> Result<()> {
        let previous = self.config.indexing.extract_image_metadata;
        if previous == enabled {
            return Ok(());
        }
        self.config.indexing.extract_image_metadata = enabled;
        if let Err(err) = self.save_config() {
            self.config.indexing.extract_image_metadata = previous;
            return Err(err);
        }
        self.restart_watcher_if_running("image metadata setting change");
        Ok(())
    }

    /// Replaces the enabled extension list and persists it.
    ///
    /// At least one valid extension is required. Changes take effect on the
    /// next indexing run; an active watcher is restarted with the new list.
    pub fn set_indexed_extensions(&mut self, extensions: &[String]) -> Result<()> {
        let selection = ExtensionSelection::new(extensions)?;
        let next = selection.to_vec();
        if next.is_empty() {
            return Err(GlintIndexError::InvalidInput(
                "at least one file extension must remain enabled".to_string(),
            ));
        }
        self.apply_indexed_extensions(next)
    }

    /// Adds one file extension and persists the change.
    ///
    /// Returns `Ok(())` without saving when the extension is already enabled.
    pub fn add_indexed_extension(&mut self, extension: &str) -> Result<()> {
        let mut selection =
            ExtensionSelection::from_normalized(self.config.indexed_extensions.clone());
        if !selection.insert(extension)? {
            return Ok(());
        }
        self.apply_indexed_extensions(selection.to_vec())
    }

    /// Removes one file extension and persists the change.
    ///
    /// The last enabled extension cannot be removed.
    pub fn remove_indexed_extension(&mut self, extension: &str) -> Result<()> {
        let normalized = crate::config::normalize_extension(extension)?;
        let mut selection =
            ExtensionSelection::from_normalized(self.config.indexed_extensions.clone());
        if !selection.remove(&normalized)? {
            return Err(GlintIndexError::InvalidInput(format!(
                "file extension not enabled: {normalized}"
            )));
        }
        if selection.is_empty() {
            return Err(GlintIndexError::InvalidInput(
                "at least one file extension must remain enabled".to_string(),
            ));
        }
        self.apply_indexed_extensions(selection.to_vec())
    }

    /// Restores the built-in parser extensions and persists the change.
    pub fn reset_indexed_extensions(&mut self) -> Result<()> {
        self.apply_indexed_extensions(crate::config::builtin_extensions())
    }

    fn apply_indexed_extensions(&mut self, next: Vec<String>) -> Result<()> {
        let previous = std::mem::replace(&mut self.config.indexed_extensions, next);
        if let Err(err) = self.save_config() {
            self.config.indexed_extensions = previous;
            return Err(err);
        }
        self.restart_watcher_if_running("file format change");
        Ok(())
    }

    fn restart_watcher_if_running(&mut self, reason: &str) {
        if self.watcher.is_none() {
            return;
        }
        if let Err(err) = self.stop_watching() {
            tracing::warn!(
                target: "glintindex::watcher",
                reason,
                error = %err,
                "failed to stop watcher after configuration change"
            );
        } else if let Err(err) = self.start_watching() {
            tracing::warn!(
                target: "glintindex::watcher",
                reason,
                error = %err,
                "failed to restart watcher after configuration change"
            );
        }
    }

    /// Adds a file or directory ignore pattern and persists the change.
    ///
    /// Patterns are glob expressions matched against names at any depth.
    /// A trailing `/` restricts a pattern to directories. Invalid and
    /// catch-all patterns are rejected.
    ///
    /// # Errors
    ///
    /// Returns an error if the pattern is invalid or cannot be saved.
    pub fn add_ignored_folder(&mut self, name: String) -> Result<()> {
        let pattern = crate::config::validate_ignore_pattern(&name)?;
        if self.config.ignored_folders.contains(&pattern) {
            return Ok(());
        }
        self.config.ignored_folders.push(pattern);
        if let Err(err) = self.save_config() {
            self.config.ignored_folders.pop();
            return Err(err);
        }
        self.restart_watcher_if_running("ignore pattern change");
        Ok(())
    }

    /// Removes an ignore pattern from the configured list.
    ///
    /// # Errors
    ///
    /// Returns an error if the pattern is not found or the configuration
    /// cannot be saved.
    pub fn remove_ignored_folder(&mut self, name: &str) -> Result<()> {
        let pattern = name.trim();
        let Some(position) = self
            .config
            .ignored_folders
            .iter()
            .position(|candidate| candidate == pattern)
        else {
            return Err(GlintIndexError::InvalidInput(format!(
                "ignore pattern not found: {name}"
            )));
        };

        let removed = self.config.ignored_folders.remove(position);
        if let Err(err) = self.save_config() {
            self.config.ignored_folders.insert(position, removed);
            return Err(err);
        }
        self.restart_watcher_if_running("ignore pattern removal");
        Ok(())
    }

    /// Adds a query to the recent searches list.
    ///
    /// The query is added to the front of the list (newest first).
    /// Empty queries are ignored. Duplicates are removed.
    /// The list is limited to 20 entries maximum.
    /// Changes are persisted to the configuration file immediately.
    ///
    /// # Errors
    ///
    /// Returns an error if the configuration cannot be saved.
    pub fn add_recent_search(&mut self, query: String) -> Result<()> {
        self.config.add_recent_search(query);
        self.save_config()?;
        Ok(())
    }

    /// Returns a reference to the recent searches list.
    ///
    /// The list is ordered from newest to oldest, with a maximum
    /// of 20 entries.
    pub fn recent_searches(&self) -> &[String] {
        self.config.recent_searches()
    }

    /// Updates the application font size and persists the change.
    ///
    /// The value is clamped to the valid range (8–32) before saving.
    ///
    /// # Errors
    ///
    /// Returns an error if the configuration cannot be saved.
    pub fn set_font_size(&mut self, size: u32) -> Result<()> {
        self.config.font_size = size.clamp(8, 32);
        self.save_config()?;
        Ok(())
    }

    /// Updates the application theme and persists the change.
    ///
    /// # Errors
    ///
    /// Returns an error if the configuration cannot be saved.
    pub fn set_theme(&mut self, theme: crate::config::Theme) -> Result<()> {
        self.config.theme = theme;
        self.save_config()?;
        Ok(())
    }

    /// Updates the main split ratio and persists the change.
    ///
    /// The value is clamped to [0.15, 0.85] and converted to a
    /// percentage (0–100) for storage.
    ///
    /// # Errors
    ///
    /// Returns an error if the configuration cannot be saved.
    pub fn set_main_split_ratio(&mut self, ratio: f32) -> Result<()> {
        let clamped = ratio.clamp(0.15, 0.85);
        self.config.main_split_ratio = (clamped * 100.0).round() as u32;
        self.save_config()?;
        Ok(())
    }

    /// Updates the left sidebar width (pixels) and persists it.
    ///
    /// Clamped to [120, 900] to match the GUI panel's size range.
    /// The legacy `main_split_ratio` is kept in sync (percent of the
    /// GTK 1000pt reference) for older builds.
    ///
    /// # Errors
    ///
    /// Returns an error if the configuration cannot be saved.
    pub fn set_main_split_width(&mut self, width: u32) -> Result<()> {
        let clamped = width.clamp(120, 900);
        self.config.main_split_width = clamped;
        self.config.main_split_ratio = (clamped / 10).clamp(15, 85);
        self.save_config()?;
        Ok(())
    }

    /// Updates the startup auto-index preference and persists the change.
    ///
    /// When enabled, the GUI starts a background indexing job at startup
    /// so the index stays fresh across sessions.
    ///
    /// # Errors
    ///
    /// Returns an error if the configuration cannot be saved.
    pub fn set_index_on_startup(&mut self, enabled: bool) -> Result<()> {
        self.config.index_on_startup = enabled;
        self.save_config()?;
        Ok(())
    }

    /// Updates the fuzzy-search (typo tolerance) preference.
    ///
    /// Takes effect on the next search; frontends read the value when
    /// building a [`crate::SearchQuery`].
    ///
    /// # Errors
    ///
    /// Returns an error if the configuration cannot be saved.
    pub fn set_fuzzy_search(&mut self, enabled: bool) -> Result<()> {
        self.config.fuzzy_search = enabled;
        self.save_config()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::IndexedFolder;
    use std::fs;
    use tempfile::TempDir;

    fn test_config(tmp: &TempDir) -> AppConfig {
        AppConfig {
            index_directory: tmp.path().join("index"),
            ..AppConfig::default()
        }
    }

    fn indexed_folder_config(tmp: &TempDir, folders: Vec<IndexedFolder>) -> AppConfig {
        AppConfig {
            indexed_folders: folders,
            index_directory: tmp.path().join("index"),
            ..AppConfig::default()
        }
    }

    #[test]
    fn create_service_from_config() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp);
        let service = ApplicationService::new(config).unwrap();
        assert!(service.index_path().exists());
    }

    #[test]
    fn create_service_with_config_path() {
        let tmp = TempDir::new().unwrap();
        let config_path = tmp.path().join("config.toml");
        crate::config::loader::save(&config_path, &AppConfig::default()).unwrap();
        // Use a fresh index directory to avoid schema mismatch with existing indexes
        let config = AppConfig {
            index_directory: tmp.path().join("fresh_index"),
            ..AppConfig::default()
        };
        crate::config::loader::save(&config_path, &config).unwrap();
        let service = ApplicationService::with_config_path(&config_path).unwrap();
        assert!(service.index_path().exists());
    }

    #[test]
    fn create_service_missing_config_uses_defaults() {
        let config = crate::config::loader::load(std::path::Path::new("nonexistent.toml")).unwrap();
        assert!(config.indexed_folders.is_empty());
        assert!(!config.ignored_folders.is_empty());
    }

    #[test]
    fn index_single_folder() {
        let tmp = TempDir::new().unwrap();
        let scan_dir = tmp.path().join("scan");
        fs::create_dir(&scan_dir).unwrap();
        fs::write(scan_dir.join("hello.txt"), "hello world").unwrap();

        let config = test_config(&tmp);
        let service = ApplicationService::new(config).unwrap();
        let stats = service.index_folder(&scan_dir).unwrap();
        assert_eq!(stats.files_indexed, 1);
    }

    #[test]
    fn index_folder_with_ignored_dirs() {
        let tmp = TempDir::new().unwrap();
        let scan_dir = tmp.path().join("scan");
        fs::create_dir_all(scan_dir.join(".git/objects")).unwrap();
        fs::write(scan_dir.join("good.txt"), "content").unwrap();
        fs::write(scan_dir.join(".git/objects/abc"), "git object").unwrap();

        let config = test_config(&tmp);
        let service = ApplicationService::new(config).unwrap();
        let stats = service.index_folder(&scan_dir).unwrap();
        assert_eq!(stats.files_indexed, 1);
    }

    #[test]
    fn index_all_enabled_folders() {
        let tmp = TempDir::new().unwrap();
        let dir_a = tmp.path().join("a");
        let dir_b = tmp.path().join("b");
        fs::create_dir(&dir_a).unwrap();
        fs::create_dir(&dir_b).unwrap();
        fs::write(dir_a.join("file1.txt"), "one").unwrap();
        fs::write(dir_b.join("file2.txt"), "two").unwrap();

        let folders = vec![IndexedFolder::enabled(dir_a), IndexedFolder::enabled(dir_b)];
        let config = indexed_folder_config(&tmp, folders);
        let service = ApplicationService::new(config).unwrap();
        let results = service.index_all().unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].files_indexed, 2);
    }

    #[test]
    fn index_all_skips_disabled_folders() {
        let tmp = TempDir::new().unwrap();
        let dir_a = tmp.path().join("a");
        let dir_b = tmp.path().join("b");
        fs::create_dir(&dir_a).unwrap();
        fs::create_dir(&dir_b).unwrap();
        fs::write(dir_a.join("file1.txt"), "one").unwrap();
        fs::write(dir_b.join("file2.txt"), "two").unwrap();

        let folders = vec![
            IndexedFolder::enabled(dir_a),
            IndexedFolder::disabled(dir_b),
        ];
        let config = indexed_folder_config(&tmp, folders);
        let service = ApplicationService::new(config).unwrap();
        let results = service.index_all().unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].files_indexed, 1);
    }

    #[test]
    fn search_after_indexing() {
        let tmp = TempDir::new().unwrap();
        let scan_dir = tmp.path().join("scan");
        fs::create_dir(&scan_dir).unwrap();
        fs::write(scan_dir.join("hello.txt"), "hello world").unwrap();

        let config = test_config(&tmp);
        let service = ApplicationService::new(config).unwrap();
        service.index_folder(&scan_dir).unwrap();

        let query = SearchQuery::new("hello");
        let response = service.search(&query).unwrap();
        assert!(!response.results.is_empty());
        assert_eq!(response.results[0].document.filename(), "hello.txt");
    }

    #[test]
    fn search_empty_index() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp);
        let service = ApplicationService::new(config).unwrap();

        let query = SearchQuery::new("anything");
        let response = service.search(&query).unwrap();
        assert!(response.is_empty());
    }

    #[test]
    fn rebuild_index_clears_data() {
        let tmp = TempDir::new().unwrap();
        let scan_dir = tmp.path().join("scan");
        fs::create_dir(&scan_dir).unwrap();
        fs::write(scan_dir.join("file.txt"), "content").unwrap();

        let config = test_config(&tmp);
        let service = ApplicationService::new(config).unwrap();
        service.index_folder(&scan_dir).unwrap();

        let stats = service.statistics().unwrap();
        assert_eq!(stats.indexed_documents, 1);

        service.rebuild_index().unwrap();
        let stats = service.statistics().unwrap();
        assert_eq!(stats.indexed_documents, 0);
    }

    #[test]
    fn statistics_reflect_indexed_state() {
        let tmp = TempDir::new().unwrap();
        let scan_dir = tmp.path().join("scan");
        fs::create_dir(&scan_dir).unwrap();
        fs::write(scan_dir.join("a.txt"), "aaa").unwrap();
        fs::write(scan_dir.join("b.txt"), "bbb").unwrap();

        let folders = vec![IndexedFolder::enabled(scan_dir)];
        let config = indexed_folder_config(&tmp, folders);
        let service = ApplicationService::new(config).unwrap();
        service.index_all().unwrap();

        let stats = service.statistics().unwrap();
        assert_eq!(stats.indexed_documents, 2);
        assert_eq!(stats.indexed_folders, 1);
        assert!(stats.index_size_bytes > 0);
        assert_eq!(
            stats.index_size_bytes,
            service.statistics().unwrap().index_size_bytes
        );
    }

    #[test]
    fn config_returns_read_only_reference() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp);
        let service = ApplicationService::new(config).unwrap();
        let cfg = service.config();
        assert!(cfg.indexed_folders.is_empty());
        assert!(!cfg.ignored_folders.is_empty());
    }

    #[test]
    fn indexed_folders_returns_all() {
        let tmp = TempDir::new().unwrap();
        let folders = vec![
            IndexedFolder::enabled(tmp.path().join("a")),
            IndexedFolder::disabled(tmp.path().join("b")),
        ];
        let config = indexed_folder_config(&tmp, folders);
        let service = ApplicationService::new(config).unwrap();
        assert_eq!(service.indexed_folders().len(), 2);
    }

    #[test]
    fn enabled_folders_returns_only_enabled() {
        let tmp = TempDir::new().unwrap();
        let folders = vec![
            IndexedFolder::enabled(tmp.path().join("a")),
            IndexedFolder::disabled(tmp.path().join("b")),
        ];
        let config = indexed_folder_config(&tmp, folders);
        let service = ApplicationService::new(config).unwrap();
        assert_eq!(service.enabled_folders().len(), 1);
    }

    #[test]
    fn has_enabled_folders_true_when_enabled_exists() {
        let tmp = TempDir::new().unwrap();
        let folders = vec![IndexedFolder::enabled(tmp.path().join("a"))];
        let config = indexed_folder_config(&tmp, folders);
        let service = ApplicationService::new(config).unwrap();
        assert!(service.has_enabled_folders());
    }

    #[test]
    fn has_enabled_folders_false_when_all_disabled() {
        let tmp = TempDir::new().unwrap();
        let folders = vec![IndexedFolder::disabled(tmp.path().join("a"))];
        let config = indexed_folder_config(&tmp, folders);
        let service = ApplicationService::new(config).unwrap();
        assert!(!service.has_enabled_folders());
    }

    #[test]
    fn has_enabled_folders_false_when_empty() {
        let tmp = TempDir::new().unwrap();
        let config = indexed_folder_config(&tmp, vec![]);
        let service = ApplicationService::new(config).unwrap();
        assert!(!service.has_enabled_folders());
    }

    #[test]
    fn index_all_skips_legacy_covered_child_root() {
        let tmp = TempDir::new().unwrap();
        let parent = tmp.path().join("parent");
        let child = parent.join("child");
        fs::create_dir_all(&child).unwrap();
        fs::write(parent.join("one.txt"), "one").unwrap();
        fs::write(child.join("two.txt"), "two").unwrap();

        let folders = vec![
            IndexedFolder::enabled(child),
            IndexedFolder::enabled(parent),
        ];
        let config = indexed_folder_config(&tmp, folders);
        let service = ApplicationService::new(config).unwrap();
        let results = service.index_all().unwrap();
        assert_eq!(results.len(), 1, "covered child is not scanned separately");
        assert_eq!(service.statistics().unwrap().indexed_documents, 2);
    }

    #[test]
    fn clear_index_removes_documents() {
        let tmp = TempDir::new().unwrap();
        let scan_dir = tmp.path().join("scan");
        fs::create_dir(&scan_dir).unwrap();
        fs::write(scan_dir.join("file.txt"), "content").unwrap();

        let config = test_config(&tmp);
        let service = ApplicationService::new(config).unwrap();
        service.index_folder(&scan_dir).unwrap();
        assert_eq!(service.statistics().unwrap().indexed_documents, 1);

        service.clear_index().unwrap();
        assert_eq!(service.statistics().unwrap().indexed_documents, 0);
    }

    #[test]
    fn add_folder_adds_to_config() {
        let tmp = TempDir::new().unwrap();
        let config_path = tmp.path().join("config.toml");
        let test_dir = tmp.path().join("docs");
        fs::create_dir(&test_dir).unwrap();

        let config = AppConfig {
            index_directory: tmp.path().join("index"),
            ..Default::default()
        };
        crate::config::loader::save(&config_path, &config).unwrap();

        let mut service = ApplicationService::with_config_path(&config_path).unwrap();
        service.add_folder(&test_dir).unwrap();

        let loaded = crate::config::loader::load(&config_path).unwrap();
        assert_eq!(loaded.indexed_folders.len(), 1);
        assert!(loaded.indexed_folders[0].enabled);
    }

    #[test]
    fn add_folder_rejects_duplicate() {
        let tmp = TempDir::new().unwrap();
        let config_path = tmp.path().join("config.toml");
        let test_dir = tmp.path().join("docs");
        fs::create_dir(&test_dir).unwrap();

        let resolved = test_dir.canonicalize().unwrap();
        let config = AppConfig {
            indexed_folders: vec![IndexedFolder::enabled(resolved)],
            index_directory: tmp.path().join("index"),
            ..Default::default()
        };
        crate::config::loader::save(&config_path, &config).unwrap();

        let mut service = ApplicationService::with_config_path(&config_path).unwrap();
        let result = service.add_folder(&test_dir);
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("already configured")
        );
    }

    #[test]
    fn add_folder_rejects_child_covered_by_enabled_parent() {
        let tmp = TempDir::new().unwrap();
        let config_path = tmp.path().join("config.toml");
        let parent = tmp.path().join("parent");
        let child = parent.join("child");
        fs::create_dir_all(&child).unwrap();
        let parent = parent.canonicalize().unwrap();

        let config = AppConfig {
            indexed_folders: vec![IndexedFolder::enabled(parent)],
            index_directory: tmp.path().join("index"),
            ..Default::default()
        };
        crate::config::loader::save(&config_path, &config).unwrap();
        let mut service = ApplicationService::with_config_path(&config_path).unwrap();

        let error = service.add_folder(&child).unwrap_err().to_string();
        assert!(error.contains("covered by"), "{error}");
        assert_eq!(service.indexed_folders().len(), 1);
    }

    #[test]
    fn add_folder_rejects_parent_of_enabled_child() {
        let tmp = TempDir::new().unwrap();
        let config_path = tmp.path().join("config.toml");
        let parent = tmp.path().join("parent");
        let child = parent.join("child");
        fs::create_dir_all(&child).unwrap();
        let child = child.canonicalize().unwrap();

        let config = AppConfig {
            indexed_folders: vec![IndexedFolder::enabled(child)],
            index_directory: tmp.path().join("index"),
            ..Default::default()
        };
        crate::config::loader::save(&config_path, &config).unwrap();
        let mut service = ApplicationService::with_config_path(&config_path).unwrap();

        let error = service.add_folder(&parent).unwrap_err().to_string();
        assert!(error.contains("contains already enabled"), "{error}");
        assert_eq!(service.indexed_folders().len(), 1);
    }

    #[test]
    fn add_folder_allows_parent_of_disabled_child() {
        let tmp = TempDir::new().unwrap();
        let config_path = tmp.path().join("config.toml");
        let parent = tmp.path().join("parent");
        let child = parent.join("child");
        fs::create_dir_all(&child).unwrap();
        let child = child.canonicalize().unwrap();

        let config = AppConfig {
            indexed_folders: vec![IndexedFolder::disabled(child)],
            index_directory: tmp.path().join("index"),
            ..Default::default()
        };
        crate::config::loader::save(&config_path, &config).unwrap();
        let mut service = ApplicationService::with_config_path(&config_path).unwrap();

        service.add_folder(&parent).unwrap();
        assert_eq!(service.indexed_folders().len(), 2);
    }

    #[test]
    fn enabling_folders_rejects_new_overlaps() {
        let tmp = TempDir::new().unwrap();
        let config_path = tmp.path().join("config.toml");
        let parent = tmp.path().join("parent");
        let child = parent.join("child");
        fs::create_dir_all(&child).unwrap();
        let parent = parent.canonicalize().unwrap();
        let child = child.canonicalize().unwrap();

        let config = AppConfig {
            indexed_folders: vec![
                IndexedFolder::enabled(parent.clone()),
                IndexedFolder::disabled(child.clone()),
                IndexedFolder::disabled(tmp.path().join("other")),
            ],
            index_directory: tmp.path().join("index"),
            ..Default::default()
        };
        crate::config::loader::save(&config_path, &config).unwrap();
        let mut service = ApplicationService::with_config_path(&config_path).unwrap();
        assert!(service.enable_folder(&child).is_err());

        service.disable_folder(&parent).unwrap();
        service.enable_folder(&child).unwrap();
        assert!(service.enable_folder(&parent).is_err());
    }

    #[test]
    fn add_folder_rejects_invalid_path() {
        let tmp = TempDir::new().unwrap();
        let config_path = tmp.path().join("config.toml");

        let config = AppConfig {
            index_directory: tmp.path().join("index"),
            ..Default::default()
        };
        crate::config::loader::save(&config_path, &config).unwrap();

        let mut service = ApplicationService::with_config_path(&config_path).unwrap();
        let result = service.add_folder(Path::new("/nonexistent/path/that/does/not/exist"));
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("cannot resolve path")
        );
    }

    #[test]
    fn remove_folder_removes_from_config() {
        let tmp = TempDir::new().unwrap();
        let config_path = tmp.path().join("config.toml");
        let test_dir = tmp.path().join("docs");
        fs::create_dir(&test_dir).unwrap();

        let resolved = test_dir.canonicalize().unwrap();
        let config = AppConfig {
            indexed_folders: vec![IndexedFolder::enabled(resolved)],
            index_directory: tmp.path().join("index"),
            ..Default::default()
        };
        crate::config::loader::save(&config_path, &config).unwrap();

        let mut service = ApplicationService::with_config_path(&config_path).unwrap();
        service.remove_folder(&test_dir).unwrap();

        let loaded = crate::config::loader::load(&config_path).unwrap();
        assert!(loaded.indexed_folders.is_empty());
    }

    #[test]
    fn remove_folder_rejects_unconfigured() {
        let tmp = TempDir::new().unwrap();
        let config_path = tmp.path().join("config.toml");
        let test_dir = tmp.path().join("docs");
        fs::create_dir(&test_dir).unwrap();

        let config = AppConfig {
            index_directory: tmp.path().join("index"),
            ..Default::default()
        };
        crate::config::loader::save(&config_path, &config).unwrap();

        let mut service = ApplicationService::with_config_path(&config_path).unwrap();
        let result = service.remove_folder(&test_dir);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("not configured"));
    }

    #[test]
    fn enable_folder_sets_enabled() {
        let tmp = TempDir::new().unwrap();
        let config_path = tmp.path().join("config.toml");
        let test_dir = tmp.path().join("docs");
        fs::create_dir(&test_dir).unwrap();

        let resolved = test_dir.canonicalize().unwrap();
        let config = AppConfig {
            indexed_folders: vec![IndexedFolder::disabled(resolved)],
            index_directory: tmp.path().join("index"),
            ..Default::default()
        };
        crate::config::loader::save(&config_path, &config).unwrap();

        let mut service = ApplicationService::with_config_path(&config_path).unwrap();
        service.enable_folder(&test_dir).unwrap();

        let loaded = crate::config::loader::load(&config_path).unwrap();
        assert!(loaded.indexed_folders[0].enabled);
    }

    #[test]
    fn disable_folder_sets_disabled() {
        let tmp = TempDir::new().unwrap();
        let config_path = tmp.path().join("config.toml");
        let test_dir = tmp.path().join("docs");
        fs::create_dir(&test_dir).unwrap();

        let resolved = test_dir.canonicalize().unwrap();
        let config = AppConfig {
            indexed_folders: vec![IndexedFolder::enabled(resolved)],
            index_directory: tmp.path().join("index"),
            ..Default::default()
        };
        crate::config::loader::save(&config_path, &config).unwrap();

        let mut service = ApplicationService::with_config_path(&config_path).unwrap();
        service.disable_folder(&test_dir).unwrap();

        let loaded = crate::config::loader::load(&config_path).unwrap();
        assert!(!loaded.indexed_folders[0].enabled);
    }

    #[test]
    fn enable_folder_rejects_unconfigured() {
        let tmp = TempDir::new().unwrap();
        let config_path = tmp.path().join("config.toml");
        let test_dir = tmp.path().join("docs");
        fs::create_dir(&test_dir).unwrap();

        let config = AppConfig {
            index_directory: tmp.path().join("index"),
            ..Default::default()
        };
        crate::config::loader::save(&config_path, &config).unwrap();

        let mut service = ApplicationService::with_config_path(&config_path).unwrap();
        let result = service.enable_folder(&test_dir);
        assert!(result.is_err());
    }

    #[test]
    fn disable_folder_rejects_unconfigured() {
        let tmp = TempDir::new().unwrap();
        let config_path = tmp.path().join("config.toml");
        let test_dir = tmp.path().join("docs");
        fs::create_dir(&test_dir).unwrap();

        let config = AppConfig {
            index_directory: tmp.path().join("index"),
            ..Default::default()
        };
        crate::config::loader::save(&config_path, &config).unwrap();

        let mut service = ApplicationService::with_config_path(&config_path).unwrap();
        let result = service.disable_folder(&test_dir);
        assert!(result.is_err());
    }

    #[test]
    fn save_config_fails_without_path() {
        let tmp = TempDir::new().unwrap();
        let test_dir = tmp.path().join("docs");
        fs::create_dir(&test_dir).unwrap();

        let config = AppConfig {
            index_directory: tmp.path().join("index"),
            ..Default::default()
        };
        let mut service = ApplicationService::new(config).unwrap();
        let result = service.add_folder(&test_dir);
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("no configuration file")
        );
    }

    #[test]
    fn start_and_stop_watching() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp);
        let mut service = ApplicationService::new(config).unwrap();

        let status = service.watcher_status();
        assert!(!status.is_running);

        service.start_watching().unwrap();
        let status = service.watcher_status();
        assert!(status.is_running);

        service.stop_watching().unwrap();
        let status = service.watcher_status();
        assert!(!status.is_running);
    }

    #[test]
    fn start_watching_is_idempotent() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp);
        let mut service = ApplicationService::new(config).unwrap();

        service.start_watching().unwrap();
        service.start_watching().unwrap();
        assert!(service.watcher_status().is_running);

        service.stop_watching().unwrap();
    }

    #[test]
    fn stop_watching_is_idempotent() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp);
        let mut service = ApplicationService::new(config).unwrap();

        service.stop_watching().unwrap();
        service.stop_watching().unwrap();
        assert!(!service.watcher_status().is_running);
    }

    #[test]
    fn watcher_status_shows_watched_dirs() {
        let tmp = TempDir::new().unwrap();
        let scan_dir = tmp.path().join("scan");
        fs::create_dir(&scan_dir).unwrap();

        let folders = vec![IndexedFolder::enabled(scan_dir.clone())];
        let config = indexed_folder_config(&tmp, folders);
        let mut service = ApplicationService::new(config).unwrap();

        service.start_watching().unwrap();
        let status = service.watcher_status();
        assert!(status.is_running);
        assert_eq!(status.watched_dirs.len(), 1);
        assert_eq!(status.watched_dirs[0], scan_dir);

        service.stop_watching().unwrap();
    }

    #[test]
    fn watcher_status_skips_covered_child_root() {
        let tmp = TempDir::new().unwrap();
        let parent = tmp.path().join("parent");
        let child = parent.join("child");
        fs::create_dir_all(&child).unwrap();
        let parent_resolved = parent.canonicalize().unwrap();
        let folders = vec![
            IndexedFolder::enabled(child),
            IndexedFolder::enabled(parent),
        ];
        let config = indexed_folder_config(&tmp, folders);
        let mut service = ApplicationService::new(config).unwrap();

        service.start_watching().unwrap();
        let status = service.watcher_status();
        assert_eq!(status.watched_dirs, vec![parent_resolved]);
        service.stop_watching().unwrap();
    }

    #[test]
    fn watcher_status_skips_disabled_folders() {
        let tmp = TempDir::new().unwrap();
        let dir_a = tmp.path().join("a");
        let dir_b = tmp.path().join("b");
        fs::create_dir(&dir_a).unwrap();
        fs::create_dir(&dir_b).unwrap();

        let folders = vec![
            IndexedFolder::enabled(dir_a.clone()),
            IndexedFolder::disabled(dir_b),
        ];
        let config = indexed_folder_config(&tmp, folders);
        let mut service = ApplicationService::new(config).unwrap();

        service.start_watching().unwrap();
        let status = service.watcher_status();
        assert_eq!(status.watched_dirs.len(), 1);
        assert_eq!(status.watched_dirs[0], dir_a);

        service.stop_watching().unwrap();
    }

    #[test]
    fn watcher_status_default_when_not_watching() {
        let tmp = TempDir::new().unwrap();
        let config = test_config(&tmp);
        let service = ApplicationService::new(config).unwrap();

        let status = service.watcher_status();
        assert!(!status.is_running);
        assert!(status.watched_dirs.is_empty());
    }

    #[test]
    fn set_index_on_startup_persists() {
        let tmp = TempDir::new().unwrap();
        let config_path = tmp.path().join("config.toml");
        let config = test_config(&tmp);
        crate::config::loader::save(&config_path, &config).unwrap();

        let mut service = ApplicationService::with_config_path(&config_path).unwrap();
        assert!(service.config().index_on_startup);

        service.set_index_on_startup(false).unwrap();
        assert!(!service.config().index_on_startup);

        let reloaded = crate::config::loader::load(&config_path).unwrap();
        assert!(!reloaded.index_on_startup);
    }

    #[test]
    fn set_fuzzy_search_persists() {
        let tmp = TempDir::new().unwrap();
        let config_path = tmp.path().join("config.toml");
        let config = test_config(&tmp);
        crate::config::loader::save(&config_path, &config).unwrap();

        let mut service = ApplicationService::with_config_path(&config_path).unwrap();
        assert!(service.config().fuzzy_search);

        service.set_fuzzy_search(false).unwrap();
        assert!(!service.config().fuzzy_search);

        let reloaded = crate::config::loader::load(&config_path).unwrap();
        assert!(!reloaded.fuzzy_search);
    }

    #[test]
    fn extension_settings_persist_and_guard_last_format() {
        let tmp = TempDir::new().unwrap();
        let config_path = tmp.path().join("config.toml");
        let config = test_config(&tmp);
        crate::config::loader::save(&config_path, &config).unwrap();

        let mut service = ApplicationService::with_config_path(&config_path).unwrap();
        service.set_indexed_extensions(&["txt".into()]).unwrap();
        service.add_indexed_extension(".RS").unwrap();
        assert_eq!(service.indexed_extensions(), &["rs", "txt"]);

        service.remove_indexed_extension("rs").unwrap();
        assert_eq!(service.indexed_extensions(), &["txt"]);
        assert!(service.remove_indexed_extension("txt").is_err());
        drop(service);

        let mut service = ApplicationService::with_config_path(&config_path).unwrap();
        assert_eq!(service.indexed_extensions(), &["txt"]);
        service.add_indexed_extension("md").unwrap();
        assert_eq!(service.indexed_extensions(), &["md", "txt"]);

        service.reset_indexed_extensions().unwrap();
        assert_eq!(service.indexed_extensions(), service.supported_extensions());
    }

    #[test]
    fn image_metadata_setting_persists() {
        let tmp = TempDir::new().unwrap();
        let config_path = tmp.path().join("config.toml");
        let config = test_config(&tmp);
        crate::config::loader::save(&config_path, &config).unwrap();

        let mut service = ApplicationService::with_config_path(&config_path).unwrap();
        assert!(!service.extract_image_metadata());
        service.set_extract_image_metadata(true).unwrap();
        assert!(service.extract_image_metadata());
        drop(service);

        let reloaded = ApplicationService::with_config_path(&config_path).unwrap();
        assert!(reloaded.extract_image_metadata());
    }

    #[test]
    fn indexing_uses_configured_extensions() {
        let tmp = TempDir::new().unwrap();
        let docs = tmp.path().join("docs");
        fs::create_dir_all(&docs).unwrap();
        fs::write(docs.join("keep.txt"), "hello world").unwrap();
        fs::write(docs.join("skip.rs"), "fn skipped() {}").unwrap();

        let config = AppConfig {
            indexed_folders: vec![IndexedFolder::enabled(docs)],
            indexed_extensions: vec!["txt".into()],
            ..test_config(&tmp)
        };
        let service = ApplicationService::new(config).unwrap();
        let stats = service.index_all().unwrap();
        assert_eq!(stats[0].files_indexed, 2);

        // The unselected file is still searchable by filename.
        let by_name = service.search(&crate::SearchQuery::new("skip")).unwrap();
        assert_eq!(by_name.total, 1);
    }

    #[test]
    fn ignore_patterns_validate_and_persist() {
        let tmp = TempDir::new().unwrap();
        let config_path = tmp.path().join("config.toml");
        let config = test_config(&tmp);
        crate::config::loader::save(&config_path, &config).unwrap();

        let mut service = ApplicationService::with_config_path(&config_path).unwrap();
        service.add_ignored_folder(" .*/ ".into()).unwrap();
        assert!(service.ignored_folders().contains(&".*/".to_string()));

        let before = service.ignored_folders().to_vec();
        assert!(service.add_ignored_folder("*".into()).is_err());
        assert!(service.add_ignored_folder("[bad".into()).is_err());
        assert_eq!(service.ignored_folders(), before.as_slice());

        let reloaded = crate::config::loader::load(&config_path).unwrap();
        assert!(reloaded.ignored_folders.contains(&".*/".to_string()));
        service.remove_ignored_folder(".*/").unwrap();
        assert!(!service.ignored_folders().contains(&".*/".to_string()));
    }

    #[test]
    fn set_main_split_width_persists_and_syncs_ratio() {
        let tmp = TempDir::new().unwrap();
        let config_path = tmp.path().join("config.toml");
        let config = test_config(&tmp);
        crate::config::loader::save(&config_path, &config).unwrap();

        let mut service = ApplicationService::with_config_path(&config_path).unwrap();
        assert_eq!(service.config().main_split_width, 0);

        service.set_main_split_width(430).unwrap();
        assert_eq!(service.config().main_split_width(), 430);
        assert_eq!(service.config().main_split_ratio, 43);

        let reloaded = crate::config::loader::load(&config_path).unwrap();
        assert_eq!(reloaded.main_split_width, 430);

        // Values outside the panel's size range clamp to its bounds.
        service.set_main_split_width(50).unwrap();
        assert_eq!(service.config().main_split_width, 120);
        assert_eq!(service.config().main_split_ratio, 15);
        service.set_main_split_width(5000).unwrap();
        assert_eq!(service.config().main_split_width, 900);
        assert_eq!(service.config().main_split_ratio, 85);
    }
}
