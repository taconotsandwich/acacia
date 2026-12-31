use acacia_render::RenderGraphError;
use acacia_render::render_graph::{RenderGraph, RenderTextureHandle};

use crate::RuntimeRenderTexture;
use crate::engine::runtime_render_texture_handle;

/// Script-facing owned render texture import for [`RenderGraph`], matching C#
/// `RenderGraph.ImportTexture(string, RuntimeRenderTexture)`.
pub trait RenderGraphScriptExt: crate::engine::Sealed {
    /// Import an owned [`RuntimeRenderTexture`] into this render graph under `name`.
    fn import_texture(
        &mut self,
        name: &str,
        texture: &RuntimeRenderTexture,
    ) -> Result<RenderTextureHandle, RenderGraphError>;
}

impl RenderGraphScriptExt for RenderGraph {
    fn import_texture(
        &mut self,
        name: &str,
        texture: &RuntimeRenderTexture,
    ) -> Result<RenderTextureHandle, RenderGraphError> {
        acacia_render::engine::render_graph_import_texture(self, name, runtime_render_texture_handle(texture).value())
    }
}

#[cfg(test)]
#[path = "tests/render_graph_ext.rs"]
mod tests;
