use std::path::Path;

use anyhow::{Context, Result};
use clap::{Args, Subcommand, ValueEnum};
use glintindex_core::app::ApplicationService;
use glintindex_core::config::{ExtensionSelection, loader};

#[derive(Args)]
pub struct FormatsArgs {
    #[command(subcommand)]
    pub command: FormatsCommand,
}

#[derive(Subcommand)]
pub enum FormatsCommand {
    /// List content formats and built-in parser support
    ///
    /// Shows extensions whose contents are parsed and the formats supported
    /// by built-in parsers. Other files remain searchable by filename/path.
    ///
    /// # Example
    ///
    ///   glintindex formats list
    List,

    /// Enable one or more extension-based formats
    ///
    /// Accepts extensions with or without a leading dot. Changes apply on
    /// the next indexing run.
    ///
    /// # Example
    ///
    ///   glintindex formats add tex vue
    Add {
        /// Extensions to enable
        #[arg(required = true, num_args = 1..)]
        extensions: Vec<String>,
    },

    /// Disable content extraction for one or more extensions
    ///
    /// Files with removed extensions remain searchable by filename/path;
    /// their extracted contents are removed on the next indexing run.
    ///
    /// # Example
    ///
    ///   glintindex formats remove pdf docx
    Remove {
        /// Extensions to disable
        #[arg(required = true, num_args = 1..)]
        extensions: Vec<String>,
    },

    /// Replace the enabled formats with an exact list
    ///
    /// # Example
    ///
    ///   glintindex formats set txt md rs
    Set {
        /// Extensions to enable
        #[arg(required = true, num_args = 1..)]
        extensions: Vec<String>,
    },

    /// Disable all content formats (filename/path-only indexing)
    ///
    /// # Example
    ///
    ///   glintindex formats clear
    Clear,

    /// Restore the built-in parser defaults
    ///
    /// # Example
    ///
    ///   glintindex formats reset
    Reset,

    /// Enable or disable safe image EXIF metadata extraction
    ///
    /// # Example
    ///
    ///   glintindex formats image-metadata on
    ImageMetadata {
        /// Whether to extract metadata
        #[arg(value_enum)]
        action: ToggleAction,
    },
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum ToggleAction {
    On,
    Off,
}

pub fn execute(config_path: &str, command: FormatsCommand) -> Result<()> {
    let path = Path::new(config_path);

    if !loader::config_exists(path) {
        let created =
            loader::generate_default(path).context("Failed to create configuration file")?;
        if created {
            println!("Created configuration file: {}", config_path);
            println!();
        }
    }

    match command {
        FormatsCommand::List => execute_list(path),
        FormatsCommand::Add { extensions } => execute_change(path, |service| {
            let mut selection = ExtensionSelection::new(service.indexed_extensions())
                .context("Invalid configured formats")?;
            for extension in &extensions {
                selection
                    .insert(extension)
                    .with_context(|| format!("Invalid format '{extension}'"))?;
            }
            service
                .set_indexed_extensions(&selection.to_vec())
                .context("Failed to add formats")?;
            Ok(())
        }),
        FormatsCommand::Remove { extensions } => execute_change(path, |service| {
            let mut selection = ExtensionSelection::new(service.indexed_extensions())
                .context("Invalid configured formats")?;
            for extension in &extensions {
                if !selection
                    .remove(extension)
                    .with_context(|| format!("Invalid format '{extension}'"))?
                {
                    anyhow::bail!("format '{extension}' is not enabled");
                }
            }
            service
                .set_indexed_extensions(&selection.to_vec())
                .context("Failed to remove formats")?;
            Ok(())
        }),
        FormatsCommand::Set { extensions } => execute_change(path, |service| {
            service
                .set_indexed_extensions(&extensions)
                .context("Failed to set formats")?;
            Ok(())
        }),
        FormatsCommand::Clear => execute_change(path, |service| {
            service
                .set_indexed_extensions(&[])
                .context("Failed to clear content formats")?;
            Ok(())
        }),
        FormatsCommand::Reset => execute_change(path, |service| {
            service
                .reset_indexed_extensions()
                .context("Failed to reset formats")?;
            Ok(())
        }),
        FormatsCommand::ImageMetadata { action } => {
            execute_image_metadata(path, matches!(action, ToggleAction::On))
        }
    }
}

fn execute_list(config_path: &Path) -> Result<()> {
    let service = ApplicationService::with_config_path(config_path)
        .context("Failed to initialize application service")?;
    let enabled = service.indexed_extensions();
    let supported = service.supported_extensions();

    println!("Content formats ({}):", enabled.len());
    if enabled.is_empty() {
        println!("  (none)");
    } else {
        println!("  {}", enabled.join(", "));
    }

    let disabled: Vec<&str> = supported
        .iter()
        .map(String::as_str)
        .filter(|ext| !enabled.iter().any(|enabled| enabled == ext))
        .collect();
    if !disabled.is_empty() {
        println!("\nAvailable built-in formats not enabled:");
        println!("  {}", disabled.join(", "));
    }

    let custom: Vec<&str> = enabled
        .iter()
        .map(String::as_str)
        .filter(|ext| !supported.iter().any(|supported| supported == ext))
        .collect();
    if !custom.is_empty() {
        println!("\nCustom plain-text formats:");
        println!("  {}", custom.join(", "));
    }

    Ok(())
}

fn execute_change(
    config_path: &Path,
    apply: impl FnOnce(&mut ApplicationService) -> Result<()>,
) -> Result<()> {
    let mut service = ApplicationService::with_config_path(config_path)
        .context("Failed to initialize application service")?;
    apply(&mut service)?;

    println!("Content formats updated:");
    if service.indexed_extensions().is_empty() {
        println!("  (none — filename/path indexing only)");
    } else {
        println!("  {}", service.indexed_extensions().join(", "));
    }
    println!(
        "\nRun `glintindex index` to apply the change. All files remain searchable by filename/path."
    );
    Ok(())
}

fn execute_image_metadata(config_path: &Path, enabled: bool) -> Result<()> {
    let mut service = ApplicationService::with_config_path(config_path)
        .context("Failed to initialize application service")?;
    service
        .set_extract_image_metadata(enabled)
        .context("Failed to update image metadata setting")?;
    println!(
        "Image metadata extraction: {}",
        if enabled { "enabled" } else { "disabled" }
    );
    println!("\nRun `glintindex index` to refresh image metadata in existing files.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser as _;

    #[derive(clap::Parser)]
    struct TestCli {
        #[command(subcommand)]
        command: FormatsCommand,
    }

    fn write_config(tmp: &tempfile::TempDir) -> std::path::PathBuf {
        let path = tmp.path().join("config.toml");
        let config = glintindex_core::AppConfig {
            index_directory: tmp.path().join("index"),
            indexed_extensions: vec!["txt".into()],
            ..Default::default()
        };
        loader::save(&path, &config).unwrap();
        path
    }

    #[test]
    fn add_remove_and_set_update_config_atomically() {
        let tmp = tempfile::tempdir().unwrap();
        let path = write_config(&tmp);
        let path_str = path.to_str().unwrap();

        execute(
            path_str,
            FormatsCommand::Add {
                extensions: vec![".RS".into(), "md".into()],
            },
        )
        .unwrap();
        assert_eq!(
            loader::load(&path).unwrap().indexed_extensions,
            vec!["md", "rs", "txt"]
        );

        // One invalid entry aborts the whole add.
        assert!(
            execute(
                path_str,
                FormatsCommand::Add {
                    extensions: vec!["tex".into(), "bad/ext".into()],
                },
            )
            .is_err()
        );
        assert_eq!(
            loader::load(&path).unwrap().indexed_extensions,
            vec!["md", "rs", "txt"]
        );

        execute(
            path_str,
            FormatsCommand::Set {
                extensions: vec!["rst".into()],
            },
        )
        .unwrap();
        assert_eq!(loader::load(&path).unwrap().indexed_extensions, vec!["rst"]);
        execute(
            path_str,
            FormatsCommand::Remove {
                extensions: vec!["rst".into()],
            },
        )
        .unwrap();
        assert!(loader::load(&path).unwrap().indexed_extensions.is_empty());
    }

    #[test]
    fn parses_clear_command() {
        let parsed = TestCli::try_parse_from(["test", "clear"]).unwrap();
        assert!(matches!(parsed.command, FormatsCommand::Clear));
    }

    #[test]
    fn parses_image_metadata_toggle() {
        let parsed = TestCli::try_parse_from(["test", "image-metadata", "on"]).unwrap();
        assert!(matches!(
            parsed.command,
            FormatsCommand::ImageMetadata {
                action: ToggleAction::On
            }
        ));
    }

    #[test]
    fn set_requires_at_least_one_extension() {
        assert!(TestCli::try_parse_from(["test", "set"]).is_err());
    }

    #[test]
    fn parses_add_and_remove_multiple_extensions() {
        let add = TestCli::try_parse_from(["test", "add", "tex", ".vue"]).unwrap();
        match add.command {
            FormatsCommand::Add { extensions } => {
                assert_eq!(extensions, vec!["tex", ".vue"]);
            }
            _ => panic!("expected add"),
        }

        let remove = TestCli::try_parse_from(["test", "remove", "pdf"]).unwrap();
        assert!(matches!(remove.command, FormatsCommand::Remove { .. }));
    }
}
