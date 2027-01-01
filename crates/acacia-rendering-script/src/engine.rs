//! Engine-facing accessors for [`RuntimeTexture`] and [`RuntimeRenderTexture`]
//! owners that stay outside the game script API.

use acacia_gpu::{RuntimeRenderTextureEntry, RuntimeTextureEntry, TextureFormat};
use acacia_rhi::Handle;

use crate::{RuntimeRenderTexture, RuntimeTexture};

/// Seal supertrait keeping extension traits in this crate implemented only for
/// the engine types they extend.
pub trait Sealed {}

impl Sealed for acacia_render::CameraRef {}
impl Sealed for acacia_render::Graphics {}
impl Sealed for acacia_render::render_graph::RenderGraph {}

/// The registry handle owned by `texture`.
pub fn runtime_texture_handle(texture: &RuntimeTexture) -> Handle<RuntimeTextureEntry> {
    texture.handle()
}

/// The format fixed when `texture` was created.
pub fn runtime_texture_format(texture: &RuntimeTexture) -> TextureFormat {
    texture.format()
}

/// The sample count fixed when `texture` was created.
pub fn runtime_texture_sample_count(texture: &RuntimeTexture) -> u32 {
    texture.sample_count()
}

/// The registry handle owned by `texture`.
pub fn runtime_render_texture_handle(texture: &RuntimeRenderTexture) -> Handle<RuntimeRenderTextureEntry> {
    texture.handle()
}

/// The sample count fixed when `texture` was created.
pub fn runtime_render_texture_sample_count(texture: &RuntimeRenderTexture) -> u32 {
    texture.sample_count()
}
