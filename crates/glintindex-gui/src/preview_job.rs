//! Background preview generation.
//!
//! [`PreviewDispatcher`] owns one worker thread and a single-slot queue:
//! selecting another result replaces any queued job, so obsolete selections
//! are dropped instead of piling up behind slow ones. The worker builds a
//! text or image [`PreviewData`], tags it with the request id, and wakes egui.

use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use crate::app::GlintApp;
use crate::preview_model::{LineStyle, PreviewLine, PreviewModel, build_preview_model};

/// Completed preview payload sent from the worker to the UI thread.
#[derive(Debug, Clone)]
pub(crate) enum PreviewData {
    Text(PreviewModel),
    Image(Arc<glintindex_core::ImagePreview>),
    ImageError { path: PathBuf, message: String },
}

enum PreviewJobKind {
    Text {
        preview_service: glintindex_core::PreviewService,
        content: String,
        original_size: usize,
        path: PathBuf,
        query: String,
    },
    Image {
        preview_service: glintindex_core::PreviewService,
        path: PathBuf,
    },
}

struct PreviewJob {
    request_id: u64,
    kind: PreviewJobKind,
    ctx: Option<eframe::egui::Context>,
}

/// Submits preview jobs to a persistent worker, keeping only the latest.
#[derive(Clone)]
pub(crate) struct PreviewDispatcher {
    pending: Arc<Mutex<Option<PreviewJob>>>,
    wake_tx: mpsc::Sender<()>,
}

impl PreviewDispatcher {
    pub(crate) fn new(result_tx: mpsc::Sender<(u64, PreviewData)>) -> Self {
        let pending: Arc<Mutex<Option<PreviewJob>>> = Arc::new(Mutex::new(None));
        let (wake_tx, wake_rx) = mpsc::channel::<()>();
        let worker_pending = Arc::clone(&pending);
        let _ = std::thread::Builder::new()
            .name("preview-worker".to_string())
            .spawn(move || {
                while wake_rx.recv().is_ok() {
                    loop {
                        let job = worker_pending
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .take();
                        let Some(job) = job else {
                            break;
                        };
                        run_preview(job, &result_tx);
                    }
                }
            });
        Self { pending, wake_tx }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn submit(
        &self,
        request_id: u64,
        preview_service: glintindex_core::PreviewService,
        content: String,
        original_size: usize,
        path: PathBuf,
        query: String,
        ctx: Option<eframe::egui::Context>,
    ) {
        self.submit_job(PreviewJob {
            request_id,
            kind: PreviewJobKind::Text {
                preview_service,
                content,
                original_size,
                path,
                query,
            },
            ctx,
        });
    }

    pub(crate) fn submit_image(
        &self,
        request_id: u64,
        preview_service: glintindex_core::PreviewService,
        path: PathBuf,
        ctx: Option<eframe::egui::Context>,
    ) {
        self.submit_job(PreviewJob {
            request_id,
            kind: PreviewJobKind::Image {
                preview_service,
                path,
            },
            ctx,
        });
    }

    fn submit_job(&self, job: PreviewJob) {
        *self.pending.lock().unwrap_or_else(|e| e.into_inner()) = Some(job);
        let _ = self.wake_tx.send(());
    }
}

fn run_preview(job: PreviewJob, result_tx: &mpsc::Sender<(u64, PreviewData)>) {
    let data = match job.kind {
        PreviewJobKind::Text {
            preview_service,
            content,
            original_size,
            path,
            query,
        } => {
            let output =
                preview_service.generate_preview_prefix(&content, original_size, &path, &query);
            PreviewData::Text(build_preview_model(&output))
        }
        PreviewJobKind::Image {
            preview_service,
            path,
        } => match preview_service.load_image_preview(&path) {
            Ok(image) => PreviewData::Image(Arc::new(image)),
            Err(error) => PreviewData::ImageError {
                path,
                message: error.to_string(),
            },
        },
    };
    let _ = result_tx.send((job.request_id, data));
    if let Some(ctx) = job.ctx {
        ctx.request_repaint();
    }
}

fn image_error_model(path: &std::path::Path, message: &str) -> PreviewModel {
    PreviewModel {
        lines: vec![
            PreviewLine {
                number_prefix: String::new(),
                text: format!("// File path: {}", path.display()),
                style: LineStyle::Dim,
                match_ranges: Vec::new(),
            },
            PreviewLine {
                number_prefix: String::new(),
                text: format!("// Image preview unavailable: {message}"),
                style: LineStyle::Dim,
                match_ranges: Vec::new(),
            },
        ],
    }
}

impl GlintApp {
    /// Invalidates the current preview and any in-flight generation.
    ///
    /// Bumps the request id so a worker response for a superseded
    /// selection cannot repopulate the pane.
    pub(crate) fn invalidate_preview(&mut self) {
        self.preview_request_id = self.preview_request_id.wrapping_add(1);
        self.set_preview_model(None);
        self.preview_loading = false;
    }

    /// Replaces the preview with a text model and clears image state.
    pub(crate) fn set_preview_model(&mut self, model: Option<PreviewModel>) {
        self.preview_model = model;
        self.preview_image = None;
        self.preview_texture = None;
        self.preview_model_version = self.preview_model_version.wrapping_add(1);
        self.preview_layout = None;
    }

    /// Replaces the preview with an image and clears text state.
    pub(crate) fn set_preview_image(&mut self, image: Arc<glintindex_core::ImagePreview>) {
        self.preview_model = None;
        self.preview_image = Some(image);
        self.preview_texture = None;
        self.preview_model_version = self.preview_model_version.wrapping_add(1);
        self.preview_layout = None;
    }

    /// Applies the newest completed preview for the current selection.
    ///
    /// Anything whose request id does not match the current selection is
    /// dropped.
    pub(crate) fn drain_preview_channel(&mut self) {
        let Some(rx) = &self.preview_rx else { return };
        let mut newest: Option<(u64, PreviewData)> = None;
        while let Ok(msg) = rx.try_recv() {
            match &newest {
                Some((id, _)) if msg.0 <= *id => {}
                _ => newest = Some(msg),
            }
        }
        let Some((request_id, data)) = newest else {
            return;
        };
        if request_id != self.preview_request_id {
            return;
        }
        match data {
            PreviewData::Text(model) => self.set_preview_model(Some(model)),
            PreviewData::Image(image) => self.set_preview_image(image),
            PreviewData::ImageError { path, message } => {
                self.set_preview_model(Some(image_error_model(&path, &message)));
            }
        }
        self.preview_loading = false;
    }
}
