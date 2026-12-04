#![forbid(unsafe_code)]

use std::sync::Arc;

use acacia_asset::Importer;

use crate::typed_data::{TypedDataImporter, TypedDataImporters};

#[cfg(feature = "model-textures")]
pub mod atex_texture_encoder;
pub mod authored_enum;
pub mod copy_importer;
#[cfg(feature = "model-textures")]
pub mod model_importer;
pub mod source;
pub mod source_path;
pub mod typed;
pub mod typed_data;
pub mod worker_request_hooks;

pub use source_path::canonical_source_input;

pub trait ImporterRegistry {
    fn register_builtin(&mut self, importer: impl Importer);

    fn register_typed_data(&mut self, importer: Arc<dyn TypedDataImporter>);

    fn take_typed_data_importers(&mut self) -> TypedDataImporters;
}

#[cfg(test)]
#[path = "tests/contracts.rs"]
mod tests;
