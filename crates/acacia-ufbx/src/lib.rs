#![forbid(unsafe_code)]

mod external;
mod frontend;

pub use external::{ExternalTextureSource, load_external_texture_files, load_scene, resolve_external_texture_sources};
pub use frontend::{ExternalTexture, ExternalTextures, build_document, resolve_relative};
