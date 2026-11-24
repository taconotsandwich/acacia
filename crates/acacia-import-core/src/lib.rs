#![forbid(unsafe_code)]

use acacia_asset::Importer;

#[cfg(feature = "model-textures")]
pub mod atex_texture_encoder;
pub mod source;
pub mod typed;
pub mod typed_data;

pub trait ImporterRegistry {
    fn register_builtin(&mut self, importer: impl Importer);
}
