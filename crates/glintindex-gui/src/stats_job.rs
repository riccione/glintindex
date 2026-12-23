//! Background application-statistics collection.
//!
//! Statistics must never be calculated by locking the index on the UI
//! thread: background indexing owns the same mutex for its entire scan.
//! This worker waits off-thread and reports through a channel; the UI keeps
//! rendering and shows the last cached statistics until an update arrives.

use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use glintindex_core::app::ApplicationStatistics;
use glintindex_core::index::IndexService;

/// Collects current statistics on a detached worker thread.
///
/// The worker tags its response with `request_id` so newer refresh
/// requests can supersede stale results when they arrive.
pub(crate) fn spawn_statistics(
    request_id: u64,
    index_handle: Arc<Mutex<IndexService>>,
    indexed_folders: u64,
    ctx: Option<eframe::egui::Context>,
    tx: mpsc::Sender<(u64, Result<ApplicationStatistics, String>)>,
) {
    std::thread::spawn(move || {
        let result = index_handle
            .lock()
            .map_err(|err| format!("index service lock poisoned: {err}"))
            .and_then(|service| {
                service
                    .statistics()
                    .map_err(|err| format!("failed to retrieve statistics: {err}"))
            })
            .map(|stats| {
                ApplicationStatistics::new(stats.indexed_documents, indexed_folders)
                    .with_index_size_bytes(stats.index_size_bytes)
            });
        let _ = tx.send((request_id, result));
        if let Some(ctx) = ctx {
            ctx.request_repaint();
        }
    });
}
