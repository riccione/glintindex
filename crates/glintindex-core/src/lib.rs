pub mod app;
pub mod config;
pub mod error;
mod format;
mod image_metadata;
pub mod index;
pub mod logging;
pub mod metadata;
pub mod model;
pub mod parser;
pub mod preview;
pub mod scanner;
pub mod tasks;
pub mod traits;
pub mod watcher;

pub use app::{ApplicationService, ApplicationStatistics, WatcherStatus};
pub use config::{
    AppConfig, AppPaths, ExtensionSelection, Theme, builtin_extensions, normalize_extension,
};
pub use error::{GlintIndexError, Result};
pub use format::format_byte_size;
pub use image_metadata::is_available as image_metadata_available;
pub use index::{IndexService, IndexStatistics};
pub use model::{Document, IndexedFolder, SearchQuery, SearchResponse, SearchResult};
pub use parser::{DocumentMetadata, DocumentParser, ParseResult, ParserRegistry, PlainTextParser};
pub use preview::{
    Encoding, EncodingResult, HighlightedMatch, ImagePreview, ImagePreviewError, LoadConfig,
    LoadResult, PreviewConfig, PreviewLine, PreviewOutput, PreviewService, Style,
    SyntaxHighlighter, bounded_preview_slice, is_image_path, is_supported_path,
};
pub use scanner::{FilesystemScanner, NoopReporter, ProgressReporter, ScannerStatistics};
pub use tasks::{JobId, JobState, JobStatus, JobType, Progress, TaskManager};
pub use traits::{DocumentIndexer, DocumentScanner, SearchEngine};
pub use watcher::{FileWatcher, WatchEvent};
