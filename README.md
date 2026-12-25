# GlintIndex

A fast, local desktop search engine built in Rust. GlintIndex indexes your files and provides instant full-text search without sending data to the cloud.

## Overview

GlintIndex crawls configured directories, parses text content from 27+ file types, and builds a Tantivy-powered search index. It supports binary detection, configurable ignore rules, and provides both a CLI and a GUI frontend.

**Key features:**

- Full-text search with typo tolerance (fuzzy matching, toggle in Settings)
- Supports source code, markup, config, and documentation files
- Binary file detection (skips non-text content automatically)
- Configurable folder indexing with ignore rules
- CLI and GUI interfaces
- All processing happens locally — no network required

## Architecture

```
glintindex/
├── crates/
│   ├── glintindex-core    # Core library: indexing, scanning, search, config
│   ├── glintindex-cli     # Command-line interface
│   └── glintindex-gui     # GUI frontend (eframe/egui)
```

| Crate | Description |
|-------|-------------|
| `glintindex-core` | Application service, filesystem scanner, Tantivy index, configuration |
| `glintindex-cli` | Thin CLI frontend using clap |
| `glintindex-gui` | Desktop GUI using eframe/egui |

## Supported File Types

Source code: `.rs`, `.c`, `.cpp`, `.h`, `.hpp`, `.py`, `.go`, `.java`, `.kt`, `.js`, `.jsx`, `.ts`, `.tsx`

Markup & data: `.html`, `.css`, `.scss`, `.xml`, `.json`, `.yaml`, `.yml`, `.toml`, `.csv`

Documentation: `.txt`, `.md`, `.log`

Scripts: `.sh`, `.sql`

Documents: `.pdf`, `.doc`, `.docx`, `.xlsx`, `.pptx`, `.rtf`, `.odt`

## Dependencies

| Crate | Version | Purpose |
|-------|---------|---------|
| `tantivy` | 0.26.1 | Full-text search engine |
| `clap` | 4.6.1 | CLI argument parsing |
| `walkdir` | 2.5.0 | Recursive directory traversal |
| `serde` | 1.0.228 | Serialization |
| `toml` | 0.8 | Configuration file format |
| `thiserror` | 2.0.18 | Error handling |
| `anyhow` | 1.0.103 | Error context (CLI) |
| `tracing` | 0.1.44 | Structured logging |
| `eframe` | 0.36.2 | GUI framework (egui) |
| `notify` | 8.2.0 | Filesystem watching |

### Cargo Features

The `glintindex-core` crate includes optional parser features, all enabled by default:

| Feature | Description | Dependencies |
|---------|-------------|--------------|
| `parser-pdf` | PDF parsing | `pdf-extract` |
| `parser-doc` | Legacy Word DOC parsing | `unword` |
| `parser-docx` | DOCX parsing | `docx-lite`, `zip` |
| `parser-xlsx` | XLSX parsing | `calamine` |
| `parser-pptx` | PPTX parsing | `zip`, `quick-xml` |
| `parser-rtf` | RTF parsing | `rtf-parser` |
| `parser-odt` | ODT parsing | `zip`, `quick-xml` |
| `image-metadata` | Optional EXIF extraction | `kamadak-exif` |

To build without document parsers, disable default features:

```bash
cargo build --no-default-features -p glintindex-core
```

### Environment Variables

| Variable | Description |
|----------|-------------|
| `RUST_LOG` | Overrides log level from `config.toml` and `--verbose`. Default: `error`. Example: `RUST_LOG=debug` |

## Requirements

- Rust 1.88 or later (edition 2024)
- Linux, macOS, or Windows

## Installation

### From source

```bash
git clone https://github.com/riccione/glintindex.git
cd glintindex
cargo build --release
```

This builds two binaries:

- `target/release/glintindex` — GUI application
- `target/release/glintindex-cli` — CLI tool

### Using cargo install

```bash
cargo install --path crates/glintindex-cli
```

This installs the `glintindex-cli` binary.

### Pre-built releases

Download pre-built binaries from [GitHub Releases](https://github.com/riccione/glintindex/releases).

#### Linux (.deb)

```bash
# Download the .deb package for your version
sudo dpkg -i glintindex_<version>_amd64.deb

# Fix any missing dependencies
sudo apt-get install -f
```

**Requirements:** Common desktop runtime libraries (X11/Wayland client
libs and OpenGL). Most Linux desktops already provide them; the `.deb`
declares them as dependencies:

```bash
# Debian/Ubuntu — let apt resolve the declared dependencies
sudo apt-get install -f
```

#### Windows

1. Download `glintindex-windows-x64-<version>.zip`
2. Extract the ZIP to a directory of your choice
3. Run `glintindex.exe` (GUI) or `glintindex-cli.exe` (CLI)

**Note:** Required runtime DLLs are bundled in the ZIP.

#### macOS

1. Download the appropriate ZIP for your architecture:
   - `glintindex-macos-<version>.zip` (Apple Silicon / arm64)
   - `glintindex-macos-x86-64-<version>.zip` (Intel / x86_64)
2. Extract and move `GlintIndex.app` to your Applications folder
3. Right-click and select "Open" the first time (unsigned app warning)

**Note:** The `.app` bundle is self-contained.

## Usage

### Initialize configuration

```bash
glintindex-cli init
```

### Index files

Incremental: unchanged files are skipped, modified files are re-indexed, and index entries for files that no longer exist on disk are removed.

```bash
# Index all configured folders
glintindex-cli index

# Index a specific folder (also adds it to configuration)
glintindex-cli index --folder ~/Documents
```

### Manage folders

```bash
# List all configured folders
glintindex-cli folders list

# Add a folder to configuration
glintindex-cli folders add ~/Documents

# Remove a folder from configuration
glintindex-cli folders remove ~/Documents

# Enable a disabled folder
glintindex-cli folders enable ~/Documents

# Disable a folder (keeps it in config)
glintindex-cli folders disable ~/Documents
```

### Manage file formats

Every non-ignored file is searchable by filename and path. Configured content formats control which files also have their contents extracted. Built-in parser formats are enabled by default; custom extensions are read as plain text. Changes apply on the next indexing run.

```bash
# Show content formats and available built-in parsers
glintindex-cli formats list

# Enable content extraction for additional extensions
glintindex-cli formats add tex vue

# Stop extracting contents (filenames remain searchable)
glintindex-cli formats remove pdf docx

# Replace content formats with an exact list
glintindex-cli formats set txt md rs

# Restore built-in defaults
glintindex-cli formats reset

# Enable optional EXIF extraction for images (disabled by default)
glintindex-cli formats image-metadata on
```

Optional image metadata extraction reads safe descriptive EXIF fields such as dimensions, camera make/model, capture date, description, and software. GPS coordinates and personal identifiers are never extracted.

### Search

```bash
glintindex-cli search "function definition"
glintindex-cli search "TODO fix"

# With pagination
glintindex-cli search "rust" --page 2 --limit 10
```

Matching terms in result snippets are highlighted in bold yellow when
output goes to a terminal. Colors are disabled automatically when
output is piped or the `NO_COLOR` environment variable is set.

### View statistics

Shows indexed document/folder counts, total index size on disk, index location, and details of the last indexing run when available.

```bash
glintindex-cli stats
```

### Clear index

```bash
# Clear with confirmation prompt
glintindex-cli clear

# Skip confirmation
glintindex-cli clear -y
glintindex-cli clear --yes
```

### Rebuild index

Discards all existing index data, recreates the index structure, and re-indexes all configured folders.

```bash
glintindex-cli rebuild
```

### View configuration

Displays current configuration: indexed folders, ignored folders, index directory, and preview settings.

```bash
glintindex-cli config
```

### Options

```
-v, --verbose          Enable verbose logging (respects RUST_LOG)
-c, --config <path>    Config file path (default: platform-specific)
-h, --help             Print help
-V, --version          Print version
```

## GUI

The GUI application provides a graphical interface for searching and managing your indexed files.

```bash
glintindex
```

### Features

- **Live search**: Results update as you type (queries of 4+ characters)
- **All-file discovery**: Every non-ignored file is searchable by filename/path; configured content formats additionally extract searchable contents
- **Optional image metadata**: Extract safe descriptive EXIF fields from images when enabled (disabled by default)
- **File preview**: Preview with line numbers and highlighted search matches; search results show only the matching lines plus a configurable number of context lines above and below
- **Image preview**: Preview PNG, JPEG, GIF, WebP, BMP, and TIFF images directly in the preview pane with bounded decoding and downscaling
- **File actions**: Open files, reveal in file manager, copy file path
- **Settings**: Configure theme (light/dark/system), font size, indexed folders, ignored folders, and file formats to index
- **Index management**: Index all folders, rebuild index, or clear index from the GUI
- **Startup indexing**: Index runs automatically in the background on launch (configurable, default on)

### Settings

Access settings via the Settings button in the toolbar:

- **General**: Application information and fuzzy-search setting
- **Indexed Folders**: Add, remove, enable, or disable indexed folders. Nested folders are rejected when they overlap another enabled folder; legacy overlaps are scanned only once
- **Ignored Patterns**: Exclude files or directories by exact name or wildcard (`.*` for hidden names, `*.tmp`, `.*/` for hidden directories only)
- **Appearance**: Theme selection, font size (8-32pt)
- **File Formats**: Choose which extensions have contents extracted, add custom text extensions, enable optional EXIF image metadata, reset defaults, and trigger re-indexing
- **Index**: Toggle startup indexing, trigger index/rebuild/clear actions, and view indexed document/folder counts, total index size, index location, and last indexing run details

## Configuration

GlintIndex uses a TOML configuration file. Default locations:

| Platform | Config Path |
|----------|-------------|
| Linux | `~/.config/glintindex/config.toml` |
| macOS | `~/Library/Application Support/GlintIndex/config.toml` |
| Windows | `%APPDATA%/GlintIndex/config.toml` |

```toml
indexed_folders = [
  { path = "/home/user/projects", enabled = true },
  { path = "/home/user/docs", enabled = true },
]

# Exact names or glob patterns matched against file and directory names.
# A trailing "/" restricts the pattern to directories.
ignored_folders = [".git", ".svn", ".hg", "node_modules", "__pycache__", ".DS_Store"]

# File extensions whose contents are extracted (without a leading dot).
# Every non-ignored file remains searchable by filename/path.
indexed_extensions = ["txt", "md", "rs", "pdf", "docx"]

index_directory = "/home/user/.local/share/glintindex/index"

max_preview_size = 200

preview_context_lines = 3  # Context lines around each search match in previews

theme = "system"  # Options: "light", "dark", "system"
font_size = 12    # Range: 8-32

index_on_startup = true  # Auto-index in the GUI on launch

[logging]
level = "error"         # "off", "error", "warn", "info", "debug", "trace"
max_retention_days = 7  # Auto-delete logs older than N days

[indexing]
max_file_size_mb = 50     # Skip text extraction for files larger than N MB
parser_timeout_secs = 10  # Max time to parse a single document (seconds)
extract_image_metadata = false  # Optional safe EXIF extraction; disabled by default

[pagination]
default_page_size = 20   # Default results per page
max_page_size = 100      # Maximum allowable limit per page
```

If no config file exists, defaults are used with the index stored at the platform-specific location (e.g., `~/.local/share/glintindex/index` on Linux).

## Logging

GlintIndex uses structured logging via the `tracing` ecosystem. Logs are written to daily-rotating files in the platform's standard application state directory.

### Log Level Resolution

Log levels are resolved with the following priority (highest to lowest):

1. **`RUST_LOG` environment variable** — Explicit developer override
2. **`--verbose` CLI flag** — Forces level to `debug` and enables stderr output
3. **`config.toml` `[logging].level`** — Persistent user setting
4. **Hardcoded default** — `error` (silent for end users)

The default level is `error`, meaning only errors are logged. To see more output, set `level = "info"` in `config.toml` or use `RUST_LOG=info`.

### Log Rotation & Pruning

- Log files rotate **daily** (`glintindex.log.YYYY-MM-DD`)
- On startup, files older than `max_retention_days` (default: 7) are automatically deleted
- Configure retention in `config.toml`:

```toml
[logging]
max_retention_days = 14  # Keep logs for 2 weeks
```

### Log Location

| Platform | Log Path |
|----------|----------|
| Linux | `~/.local/state/glintindex/logs/` |
| macOS | `~/Library/Logs/GlintIndex/` |
| Windows | `%LOCALAPPDATA%\GlintIndex\logs\` |

The log directory is created automatically on first run.

### What is Logged

At the default `error` level, only application-level errors are visible:

- **Parser panics**: parser name, file path, recovery confirmation (`warn!`)
- **Unrecoverable failures**: application crashes, subsystem failures (`error!`)

To see more detail, raise the log level:

| Level | What appears |
|-------|-------------|
| `error` | Only fatal errors |
| `warn` | + Parser panics, corruption warnings |
| `info` | *(no info-level messages remain — all downgraded to debug)* |
| `debug` | + Per-file indexing status, scan lifecycle, watcher events |
| `trace` | + Tokenizer internals, detailed file metadata |

### Viewing Logs

```bash
# Linux — current log
cat ~/.local/state/glintindex/logs/glintindex.log

# Linux — today's rotated log
cat ~/.local/state/glintindex/logs/glintindex.log.$(date +%Y-%m-%d)

# macOS
ls ~/Library/Logs/GlintIndex/

# Windows (PowerShell)
dir "$env:LOCALAPPDATA\GlintIndex\logs\"
```

### Verbose Output (CLI)

The `--verbose` flag forces `debug` level and enables stderr output:

```bash
glintindex-cli --verbose index
```

You can also control the log level via the `RUST_LOG` environment variable (overrides everything):

```bash
RUST_LOG=debug glintindex-cli index
RUST_LOG=glintindex_core::scanner=debug glintindex-cli index
```

## Development

### Build

```bash
cargo build
```

### Run tests

```bash
cargo test --workspace
```

### Lint

```bash
cargo clippy --all-targets -- -D warnings
```

### Format

```bash
cargo fmt --all
```

### Benchmark

```bash
cargo bench -p glintindex-core
```

Individual benchmark groups:

```bash
cargo bench -p glintindex-core --bench indexing_throughput
cargo bench -p glintindex-core --bench parser_throughput
cargo bench -p glintindex-core --bench search_latency
```

Filter specific benchmarks:

```bash
cargo bench -p glintindex-core --bench indexing_throughput -- "indexing/cold/1k"
cargo bench -p glintindex-core --bench parser_throughput -- text_1kb
```

HTML reports are generated in `target/criterion/`. Open `target/criterion/report/index.html` in a browser.

System metadata (CPU, RAM, OS, Rust version, commit hash) is written to `target/criterion/metadata.json` and printed at the start of each benchmark run.

Real-world datasets can be included via environment variables:

```bash
BENCHMARK_KERNEL_PATH=/path/to/linux/kernel \
BENCHMARK_RUST_STD_PATH=/path/to/rust/library \
cargo bench -p glintindex-core
```

### Fuzz Testing

Fuzz targets test each parser with random/malformed input to find panics and crashes.

```bash
# Install cargo-fuzz (requires nightly Rust)
cargo install cargo-fuzz

# Run a specific parser fuzzer
cargo +nightly fuzz run fuzz_pptx -- -max_total_time=60

# List all fuzz targets
cargo +nightly fuzz list
```

Available targets: `fuzz_pdf`, `fuzz_docx`, `fuzz_xlsx`, `fuzz_pptx`, `fuzz_rtf`, `fuzz_odt`, `fuzz_text`.

Corpus files are seeded from `crates/glintindex-core/bench_data/` and existing scanner tests. Fuzz artifacts are git-ignored (`fuzz/artifacts/`, `fuzz/target/`, `fuzz/coverage/`).

## Contributing

1. Fork the repository
2. Create a feature branch (`git checkout -b feat/my-feature`)
3. Make your changes
4. Run tests and lints (`cargo test --workspace && cargo clippy --all-targets -- -D warnings`)
5. Format code (`cargo fmt --all`)
6. Commit with conventional style (`feat(core): add new feature`)
7. Push and open a pull request

### Commit convention

Use [Conventional Commits](https://www.conventionalcommits.org/):

- `feat(scope):` new feature
- `fix(scope):` bug fix
- `chore(scope):` maintenance
- `docs(scope):` documentation
- `test(scope):` tests
- `refactor(scope):` code restructuring

Scope is typically `core`, `cli`, or `gui`.

## Known Limitations (MVP)

- **macOS:** The `.app` bundle is self-contained but not code-signed or notarized. Users will see a Gatekeeper warning on first launch.
- **macOS:** No DMG disk image distribution. ZIP is provided for the MVP.
- **macOS:** No custom application icon yet (uses default app icon).
- **macOS x86_64:** Built via cross-compilation from the arm64 runner.
- **Windows:** No MSI or NSIS installer. ZIP distribution only.
- **Windows:** Runtime DLLs are bundled, but some rare transitive dependencies may be missing.
- **Linux:** Requires OpenGL and libxkbcommon (declared as `.deb` dependencies).

## Release

Releases are automated via GitHub Actions. When a tag matching `v*` is pushed, the workflow:

1. Runs format, lint, and test checks
2. Builds release binaries for Linux, Windows, and macOS
3. Packages artifacts (.deb, .zip, source tarball)
4. Creates a GitHub Release with generated release notes

See [`.github/workflows/release.yml`](.github/workflows/release.yml) for details.

## License

Apache License 2.0 — see [LICENSE](LICENSE) for details.
