//! The Rust script surface for runtime and render texture owners:
//! [`RuntimeTexture`], [`RenderTexture`] and [`RenderTextureDescriptor`],
//! the twins of the C# classes of `Acacia.Engine.Rendering`, over the
//! registries that `acacia-gpu` owns.
#![forbid(unsafe_code)]

pub mod engine;
mod error;
mod graphics_ext;
mod render_graph_ext;
mod render_texture;
mod runtime_texture;
pub mod script;

pub use error::{RenderTextureError, RuntimeTextureError};
pub use graphics_ext::GraphicsScriptExt;
pub use render_graph_ext::RenderGraphScriptExt;
pub use render_texture::{RenderTexture, RenderTextureDescriptor};
pub use runtime_texture::RuntimeTexture;
