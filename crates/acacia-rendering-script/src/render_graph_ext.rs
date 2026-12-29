use acacia_render::RenderGraphError;
use acacia_render::render_graph::{RenderGraph, RenderTextureHandle};

use crate::RenderTexture;
use crate::engine::render_texture_handle;

/// Script-facing owned render texture import for [`RenderGraph`], matching C#
/// `RenderGraph.ImportTexture(string, RenderTexture)`.
pub trait RenderGraphScriptExt: crate::engine::Sealed {
    /// Import an owned [`RenderTexture`] into this render graph under `name`.
    fn import_texture(&mut self, name: &str, texture: &RenderTexture) -> Result<RenderTextureHandle, RenderGraphError>;
}

impl RenderGraphScriptExt for RenderGraph {
    fn import_texture(&mut self, name: &str, texture: &RenderTexture) -> Result<RenderTextureHandle, RenderGraphError> {
        acacia_render::engine::render_graph_import_texture(self, name, render_texture_handle(texture).value())
    }
}

#[cfg(test)]
#[path = "tests/render_graph_ext.rs"]
mod tests;
