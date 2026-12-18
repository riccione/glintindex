//! Configuration management for GlintIndex.
//!
//! This module provides the application configuration, including
//! indexed folders, ignored folders, index directory, theme,
//! preview size, and recent searches.

pub mod defaults;
pub mod extensions;
pub mod ignore;
pub mod loader;
pub mod paths;

#[allow(clippy::module_inception)]
mod config;

pub use config::{AppConfig, IndexingSettings, LoggingSettings, PaginationSettings, Theme};
pub use extensions::{
    ExtensionSelection, builtin_extensions, normalize_extension, sanitize_extensions,
};
pub use ignore::{IgnoreMatcher, sanitize_ignore_patterns, validate_ignore_pattern};
pub use paths::AppPaths;
