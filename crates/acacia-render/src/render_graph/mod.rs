//! Script-safe render graph API: typed handles, resource and pass descriptors,
//! pass builders, graph context, and native execution hooks.

mod context;
mod descriptors;
mod graph;
mod handles;
mod hooks;
mod pass_builders;

pub use context::{RenderGraphContext, RenderGraphContextDesc};
pub use descriptors::{
    BlitDesc, BlurDesc, ClearDesc, ComputeDispatchDesc, DrawMeshDesc, GraphBufferDesc, GraphBufferUsage,
    GraphTextureDesc, GraphTextureSize, PrimitiveTopology, RenderSortCriteria, RenderStateBlock, RendererListDesc,
};
pub use graph::RenderGraph;
pub use handles::{RenderBufferHandle, RenderTextureHandle};
pub use hooks::{
    PassGlobals, PassKeywords, RenderGraphBlitInvocation, RenderGraphCompositeBlitBackend,
    RenderGraphCompositeBlitHook, RenderGraphComputeBackend, RenderGraphComputeBridge, RenderGraphComputeInvocation,
    RenderGraphDrawMeshInvocation, RenderGraphMaterialExecutor, RenderGraphMaterialExecutorBackend,
    RenderGraphRendererListInvocation,
};
pub use pass_builders::{ComputePassBuilder, RasterPassBuilder};

#[cfg(test)]
#[path = "../tests/render_graph/mod.rs"]
mod tests;
