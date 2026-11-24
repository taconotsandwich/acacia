#![forbid(unsafe_code)]

pub mod video_import_settings;
mod video_importer;
pub mod video_limits;
pub mod video_work;

use acacia_import_core::ImporterRegistry;

pub use video_importer::VideoImporter;

pub fn register(registry: &mut impl ImporterRegistry) {
    registry.register_builtin(VideoImporter);
}
