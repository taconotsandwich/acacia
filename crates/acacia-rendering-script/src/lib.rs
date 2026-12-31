//! The Rust script surface for runtime and render texture owners:
//! [`RuntimeTexture`], [`RuntimeRenderTexture`] and [`RenderTextureDescriptor`],
//! the twins of the C# classes of `Acacia.Engine.Rendering`, over the
//! registries that `acacia-gpu` owns.
#![forbid(unsafe_code)]

mod camera_ref_ext;
pub mod engine;
mod error;
mod graphics_ext;
mod render_graph_ext;
mod runtime_render_texture;
mod runtime_texture;
mod screen_capture;
pub mod script;

pub use camera_ref_ext::CameraRefScriptExt;
pub use error::{RuntimeRenderTextureError, RuntimeTextureError, ScreenCaptureError};
pub use graphics_ext::GraphicsScriptExt;
pub use render_graph_ext::RenderGraphScriptExt;
pub use runtime_render_texture::{RenderTextureDescriptor, RuntimeRenderTexture};
pub use runtime_texture::RuntimeTexture;
pub use screen_capture::{ScreenCapture, ScreenCaptureRequest};
