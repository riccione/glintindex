//! Background preview generation.
//!
//! [`PreviewDispatcher`] owns one worker thread and a single-slot queue:
//! selecting another result replaces any queued job, so obsolete selections
//! are dropped instead of piling up behind slow ones. The worker builds a
//! [`PreviewModel`], tags it with the request id, and wakes egui.

use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use crate::app::GlintApp;
use crate::preview_model::{PreviewModel, build_preview_model};

struct PreviewJob {
    request_id: u64,
    preview_service: glintindex_core::PreviewService,
    content: String,
    original_size: usize,
    path: PathBuf,
    query: String,
    ctx: Option<eframe::egui::Context>,
}

/// Submits preview jobs to a persistent worker, keeping only the latest.
#[derive(Clone)]
pub(crate) struct PreviewDispatcher {
    pending: Arc<Mutex<Option<PreviewJob>>>,
    wake_tx: mpsc::Sender<()>,
}

impl PreviewDispatcher {
    pub(crate) fn new(result_tx: mpsc::Sender<(u64, PreviewModel)>) -> Self {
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
        let job = PreviewJob {
            request_id,
            preview_service,
            content,
            original_size,
            path,
            query,
            ctx,
        };
        *self.pending.lock().unwrap_or_else(|e| e.into_inner()) = Some(job);
        let _ = self.wake_tx.send(());
    }
}

fn run_preview(job: PreviewJob, result_tx: &mpsc::Sender<(u64, PreviewModel)>) {
    let output = job.preview_service.generate_preview_prefix(
        &job.content,
        job.original_size,
        &job.path,
        &job.query,
    );
    let model = build_preview_model(&output);
    let _ = result_tx.send((job.request_id, model));
    if let Some(ctx) = job.ctx {
        ctx.request_repaint();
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

    /// Replaces the preview model and invalidates its cached layout.
    pub(crate) fn set_preview_model(&mut self, model: Option<PreviewModel>) {
        self.preview_model = model;
        self.preview_model_version = self.preview_model_version.wrapping_add(1);
        self.preview_layout = None;
    }

    /// Applies a completed background preview for the current selection.
    ///
    /// Newest-wins within the drain; anything whose request id does not
    /// match the current selection is dropped.
    pub(crate) fn drain_preview_channel(&mut self) {
        let Some(rx) = &self.preview_rx else { return };
        let mut newest: Option<(u64, PreviewModel)> = None;
        while let Ok(msg) = rx.try_recv() {
            match &newest {
                Some((id, _)) if msg.0 <= *id => {}
                _ => newest = Some(msg),
            }
        }
        let Some((request_id, model)) = newest else {
            return;
        };
        if request_id != self.preview_request_id {
            return;
        }
        self.set_preview_model(Some(model));
        self.preview_loading = false;
    }
}
