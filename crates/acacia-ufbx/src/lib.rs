#![forbid(unsafe_code)]

mod frontend;

pub use frontend::{ExternalTexture, ExternalTextures, build_document, resolve_relative};
