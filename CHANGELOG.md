## [0.7.0] - 2026-12-24

### Bug Fixes

- *(gui)* Keep settings responsive during indexing
- *(core)* Reclaim obsolete segment files after clear
- *(metadata)* Compact database after clearing rows
- *(core)* Drain writers before reclaiming cleared index files
- *(gui)* Improve font size slider contrast and readout
- *(gui)* Reserve gap between folder path and actions

### Documentation

- Document filename indexing and optional image metadata
- Document image preview support

### Features

- *(core)* Index all filenames and add optional image metadata
- *(cli)* Expose content formats and image metadata toggle
- *(gui)* Configure image metadata extraction
- *(core)* Run index clearing as a background task
- *(gui)* Apply semantic light and dark theme tokens
- *(gui)* Add segmented theme selector
- *(gui)* Refine indexed folder rows and actions
- *(gui)* Refine ignored pattern rows and controls
- *(core)* Add bounded image preview decoding
- *(gui)* Render image previews in preview pane

### Miscellaneous Tasks

- *(release)* Prepare release v0.7.0
## [0.6.0] - 2026-12-18

### Bug Fixes

- *(core)* Adapt ODT/PPTX parsers to zip 9 and quick-xml 0.42
- *(core)* Update benchmarks for rand 0.10 and collapsible-if

### Documentation

- Describe preview match highlighting
- Document configurable file formats
- Document legacy doc support
- Document stats index size and settings page
- Describe stats under index settings
- Document wildcard ignore patterns

### Features

- *(core)* Add configurable indexed file extensions
- *(cli)* Manage indexed file formats
- *(gui)* Add file formats settings page
- *(parser)* Add legacy doc document parser
- *(config)* Include doc in default indexed formats
- *(core)* Expose index size in application statistics
- *(cli)* Show index size in stats output
- *(gui)* Add stats settings page
- *(core)* Add glob-based ignore matcher
- *(core)* Apply wildcard ignore patterns to scanner and watcher
- *(gui)* Edit wildcard ignore patterns in settings

### Miscellaneous Tasks

- Update dependencies
- Update dependencies in lock file
- Update release workflow to the latest
- *(release)* Prepare release v0.6.0
- Update CHANGELOG

### Other

- *(preview)* Add plain preview latency benchmark

### Performance

- *(core)* Select preview lines before syntax highlighting
- *(gui)* Load previews without syntax highlighting

### Refactor

- Collapse nested conditionals into let-chains
- *(core)* Decode UTF-16 with as_chunks
- *(gui)* Move statistics back under index page

### Testing

- *(gui)* Derive panel state ids from parent scope
- *(fuzz)* Add legacy doc parser fuzz target
## [0.5.0] - 2026-10-13

### Miscellaneous Tasks

- *(release)* Restrict cargo-release to release branches, disable tagging
- Release glintindex version 0.5.0
- *(release)* Configure custom pre-release commit message
## [main] - 2026-10-13

### Bug Fixes

- *(gui)* Scale settings nav width with font size
- *(gui)* Apply font size only on slider release or input commit
- *(gui)* Align clear button inside search input
- *(gui)* Keep default cursor over search result rows
- *(preview)* Bound preview input and line length
- *(gui)* Highlight selected result row
- *(gui)* Wake UI when background search responds
- *(preview)* Key preview cache by source fingerprint
- *(gui)* Stop decaying split ratio across restarts

### Features

- *(gui)* Replace GTK4 with eframe/egui application
- *(gui)* Add clear button to search input
- *(gui)* Require four-character minimum for search
- *(gui)* Generate previews asynchronously
- *(core)* Add configurable fuzzy search
- *(gui)* Fuzzy search toggle in settings
- *(gui)* Remember sidebar width in pixels
- *(gui)* Widen settings nav panel

### Miscellaneous Tasks

- *(gui)* Update packaging and docs for eframe migration
- Migrate release workflow to reusable workflow

### Refactor

- *(gui)* Extract preview model from GTK buffer rendering
## [0.4.1] - 2026-10-11

### Bug Fixes

- *(gui)* Clear stale startup indexing status when job completes
- *(core,gui)* Prevent zero search limit from failing queries and poisoning pagination
- *(gui)* Clear preview when search input is emptied or query changes
- *(core)* Apply fuzzy/prefix search only to tokens absent from the index
- *(core)* Scale fuzzy distance by token length to stop short-prefix noise

### Features

- *(core)* Remove deleted files during index scan
- Index on startup (configurable, default on)
- *(core)* Limit preview to context lines around search matches
- *(gui)* Render match highlights and line gaps in preview
- *(cli)* Highlight matching terms in search results
- *(gui)* Move file path from results list to preview header

### Miscellaneous Tasks

- Release glintindex version 0.4.1
- Update CHANGELOG
## [0.4.0] - 2026-08-28

### Bug Fixes

- *(gui)* Show error message when start_indexing fails on Welcome screen (#52)
- *(gui)* Fix borrow conflict in settings progress polling and auto-start on reopen (#53)
- *(core)* Add RemoveLongFilter to Tantivy tokenizer
- *(gui)* Offload search to background thread with debouncing
- *(index)* Auto-recreate index on schema mismatch
- *(gui)* Discard stale search results when input is cleared #67

### Documentation

- Add fuzz testing section to README
- Update README for logging redesign
- Add [pagination] section to config template and README
- Add pagination example to README search section
- Update README to mention typo-tolerant search

### Features

- *(index)* Add configurable incremental commits (#50)
- *(gui)* Async indexing with progress on Welcome screen (#51)
- *(core)* Expose index_service_handle for background search
- *(config)* Add LoggingSettings to AppConfig
- *(logging)* Implement daily rotation and startup log pruning
- *(logging)* Wire config-based log level in CLI and GUI
- *(config)* Add IndexingSettings with file size and parser timeout limits
- *(model)* Add is_metadata_only field to Document
- *(index)* Add is_metadata_only to Tantivy schema and mapper
- *(scanner)* Metadata-only fallback for failed file processing
- *(core)* Wire indexing config to scanner
- *(gui)* Show placeholder for metadata-only indexed files
- *(config)* Add PaginationSettings with page size and max limit
- *(model)* Add SearchResponse struct with pagination metadata
- *(model)* Add offset and limit fields to SearchQuery
- *(cli)* Add pagination flags and paginated search output
- *(gui)* Add pagination state and search channel to `WindowState`
- *(gui)* Rebuild status bar with integrated pagination controls
- *(gui)* Wire pagination into toolbar search flow
- *(core)* Add fuzzy search with typo-tolerant prefix matching

### Miscellaneous Tasks

- Bump version to v0.3.0 for release (#55)
- Fix GTK CI failures using xvfb and single-threaded tests
- Remove unused rayon workspace dependency
- Add fuzz workspace and exclude from main workspace
- Exclude fuzz artifacts from git
- *(ci)* Pin github actions to full commit SHAs
- *(release)* Prepare v0.4.0

### Other

- *(core)* Add criterion benchmark suite for baseline performance (#48)
- Add rust-toolchain.toml

### Performance

- *(index)* Batch SQLite metadata writes in single transaction (#54)
- *(search)* Combine Count and TopDocs into single-pass tuple collector

### Refactor

- *(scanner)* Remove double directory traversal for single-pass scanning (#49)
- Downgrade noisy per-file tracing calls to debug
- *(search)* Update SearchEngine trait to return SearchResponse
- *(search)* Propagate SearchResponse through service and scanner layers
- *(gui)* Extract `spawn_search` helper in toolbar

### Styling

- *(gui)* Apply rustfmt to test helpers

### Testing

- *(gui)* Make internal APIs accessible for tests
- *(gui)* Add integration tests for settings, search, preview, themes
- *(fuzz)* Add fuzz targets for all 7 document parsers
- *(fuzz)* Seed corpus from bench_data and scanner tests
- Use unique temp index directories in GUI tests
- *(cli)* Add tests for search pagination flags
## [0.2.0] - 2026-07-19

### Bug Fixes

- *(ci)* Resolve Windows GTK4 DLL collection failure (#36)
- *(gui)* Suppress console window on Windows release builds (#38)

### Documentation

- Initialize git-cliff configuration and generate CHANGELOG for v0.1.0 (#35)

### Features

- *(gui)* Replace GTK file chooser with rfd native dialog (#41)
- *(gui)* Add first-run empty state for unconfigured applications (#46)

### Miscellaneous Tasks

- Strip release step and configure artifact upload for windows testing (#43)

### Refactor

- *(preview)* Unify preview rendering on indexed content (#45)
## [0.1.0] - 2026-07-15

### Bug Fixes

- *(core)* Resolve field_reassign_with_default clippy warnings in tests
- *(core)* Reload reader after index rebuild to ensure stale data is cleared
- *(core)* Use lowercase theme value in generated config file
- *(core)* Include all required fields in generated config file
- *(core)* Expand tilde in index_directory path after config loading
- *(core)* Use dirs::data_local_dir() for cross-platform default paths
- *(core)* Use platform-specific paths in generated config and tilde expansion
- *(gui)* Fill remaining vertical space in split view
- Resolve clippy warnings for preview integration
- Remove unused import in preview tests
- *(gui)* Render syntax-highlighted text on gray background
- *(cli)* Use tempfile::TempDir in init tests to fix CI failure
- *(core)* Share IndexService between main thread and background workers
- *(core)* Run_rebuild() now re-indexes after clearing the index
- *(core)* Pre-count files before scanning for accurate progress bar
- *(gui)* Enable text selection in preview by providing on_action
- *(gui)* Reuse PreviewService across clicks to avoid reloading syntax definitions
- *(gui)* Sanitize preview text to prevent cosmic-text crash on RTL characters
- *(gui)* Fix settings sidebar navigation not switching pages
- *(gui)* Fix Stack child name mismatch in settings sidebar
- *(gui)* Show user-friendly names in settings sidebar
- *(gui)* Add close button and toggle behavior to Settings window
- *(gui)* Make search results display in the results list
- *(gui)* Show preview in right pane when clicking search result
- *(gui)* Remove open::that() from results list that opened shell
- *(gui)* Fix Settings window close by button and Esc key
- *(gui)* Remove modal from Settings window so button toggle works
- *(core)* Prevent duplicate documents on re-index
- *(gui)* Use set_visible(false) instead of close() for Settings window
- *(gui)* Pass window reference to general::build() to prevent crash
- *(gui)* Remove self-grouping of CheckButton in Appearance settings
- *(gui)* Stop idle callbacks that caused 100% CPU after window close
- *(gui)* Fix theme system with explicit colors and single CssProvider
- *(gui)* Remove expect() from ThemeManager and fix font CSS provider lifecycle
- *(gui)* Embed CSS files in binary to fix theme switching
- *(gui)* Add text color and headerbar styling to dark theme
- *(gui)* Fix clipboard, dark theme, and header bar rendering

### Documentation

- Add comprehensive README with setup, usage, and contributing guide
- Update README with folders and clear command documentation
- *(readme)* Fix inaccuracies and add missing documentation (#32)

### Features

- *(core)* Add core library skeleton with module stubs
- *(cli)* Add cli binary skeleton with clap argument parsing
- *(gui)* Add gui binary skeleton with iced window
- *(core)* Add centralized error handling with thiserror
- *(core)* Add domain model types for documents, queries, results, and folders
- *(core)* Add configuration system with TOML loader
- *(core)* Add public traits for document indexing, scanning, and search
- *(core)* Add tracing logging initialization
- *(core)* Wire up public API exports in lib.rs
- *(core)* Extend error handling with Tantivy error conversions
- *(core)* Add Tantivy schema and domain mapping layer
- *(core)* Add IndexStatistics type for index health metrics
- *(core)* Implement IndexService with full Tantivy-backed search engine
- *(core)* Wire up index module facade and public API exports
- *(core)* Add walkdir dependency for filesystem scanning
- *(core)* Implement filesystem scanner with directory walking, ignore rules, and binary detection
- *(core)* Wire up scanner module facade and public API exports
- *(core)* Add ApplicationStatistics and IndexingResult types
- *(core)* Implement ApplicationService with indexing, search, and lifecycle methods
- *(core)* Wire up app module facade and public API exports
- *(cli)* Rename binary to glintindex and add tracing dependencies
- *(cli)* Implement CLI argument parsing with clap derive API
- *(cli)* Implement index, search, stats, rebuild, and config commands
- *(cli)* Add graceful error handling with non-zero exit code
- *(core)* Add config file auto-generation with commented examples
- *(cli)* Add init command for first-time setup
- *(cli)* Auto-generate config on first index run
- *(core)* Add dirs crate for cross-platform directory resolution
- *(cli)* Persist --folder to index.toml when indexing
- *(core)* Add folder management and clear_index to ApplicationService
- *(cli)* Add folders and clear commands
- *(core)* Add filesystem watcher for automatic incremental index updates
- *(gui)* Implement application message types
- *(gui)* Implement application state management
- *(gui)* Implement search bar widget
- *(gui)* Implement results list and preview widgets
- *(gui)* Implement status bar widget
- *(gui)* Implement main page layout
- *(gui)* Implement Iced application entry point
- *(gui)* Add minimal theme module
- *(gui)* Implement main entry point with Iced application
- *(core)* Add ignored_folders management to ApplicationService
- *(gui)* Extend message types for settings window
- *(gui)* Extend application state for settings management
- *(gui)* Implement settings window pages and navigation
- *(gui)* Wire settings into application and add settings button
- *(core)* Add AppPaths as single source of truth for filesystem locations
- *(cli)* Use AppPaths for default config path
- *(gui)* Use ApplicationService::with_default_config() instead of hardcoded paths
- Implement better search experience
- *(core)* Implement preview module with syntax highlighting and encoding detection
- *(gui)* Integrate preview service with syntax highlighting and line numbers
- *(core)* Add rich document parsers for PDF, DOCX, XLSX, PPTX, RTF, and ODT
- *(core)* Make document parsing pipeline fault-tolerant
- *(core,gui)* Implement background indexing with progress reporting
- *(core,cli,gui)* Implement indexing progress reporting
- *(gui)* Make preview pane text selectable via text_editor
- *(gui)* Migrate from Iced to GTK4
- *(gui)* Implement full Settings window in GTK4
- *(core)* Add SQLite metadata storage for indexed files
- *(core)* Metadata-based incremental indexing with detailed statistics
- *(core,cli,gui)* Show same indexing stats after rebuild in CLI and GUI
- *(gui)* Add configurable application font size
- *(gui)* Persistent split pane sizing for main window
- *(gui)* Implement theme system with CSS-based styling
- *(gui)* Add file actions (Open, Open Folder, Copy Path)
- *(core)* Implement prefix search using FuzzyTermQuery::new_prefix

### Miscellaneous Tasks

- Initialize cargo workspace with shared dependencies
- Add rustfmt and clippy configuration
- Add basic CI with fmt, lint and tests
- *(core)* Add toml, thiserror, and tracing-subscriber dependencies
- *(core)* Remove unused stub modules and update Cargo.lock
- *(core)* Add tantivy and tempfile dependencies
- *(core)* Remove unused search stub module
- Add index.toml to gitignore
- *(gui)* Add GUI MVP dependencies to workspace
- *(gui)* Add rfd dependency for native folder dialogs
- Update Cargo.lock after removing dirs from GUI
- Add missing gtk4 system dependencies to CI workflow
- *(ci)* Add packaging assets and update documentation for releases
- *(release)* Add release workflow with cross-platform builds
- Optimize release workflow and centralize version management
- Fix release workflow failures across Linux, Windows, and macOS (#31)
- *(release)* Adapt workflow to build and package both CLI and GUI crates (#34)

### Other

- Fix layout bug by keeping the preview action bar fixed at bottom

### Refactor

- *(gui)* Update module declarations
- *(gui)* Remove old theme directory module
- *(gui)* Introduce Appearance settings page
- *(gui)* Unify theme and font-size into single CSS provider

### Styling

- *(gui)* Apply rustfmt to settings window code
- Apply rustfmt formatting
- Apply cargo fmt
