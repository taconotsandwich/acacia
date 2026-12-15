#![forbid(unsafe_code)]

pub mod video_import_settings;
mod video_importer;
pub mod video_limits;
pub mod video_work;

use acacia_import_core::ImporterRegistry;
use acacia_import_core::worker_request_hooks::{WorkerRequestCleanupError, WorkerRequestHook, WorkerRequestHooks};

pub use video_importer::VideoImporter;

pub fn register(registry: &mut impl ImporterRegistry) {
    acacia_ui_authoring::register_ui_authoring_fragment(acacia_video::video_authoring_fragment);
    registry.register_builtin(VideoImporter);
}

pub fn register_worker_request_hooks(hooks: &mut WorkerRequestHooks) {
    hooks.register(WorkerRequestHook::new(
        "video",
        |request| video_work::timeout(request.settings()),
        cleanup_request,
    ));
}

fn cleanup_request(request: &acacia_asset::ImportExecuteRequest) -> Result<(), WorkerRequestCleanupError> {
    video_work::cleanup(request).map_err(|source| WorkerRequestCleanupError::Io {
        action: "remove partial video import",
        source,
    })
}
