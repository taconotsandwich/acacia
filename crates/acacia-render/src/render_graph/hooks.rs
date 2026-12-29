use std::any::Any;
use std::sync::Arc;

use acacia_core::{AssetId, Color};
use acacia_ecs::{Resource, World};
use acacia_gpu::{BufferStore, GpuBufferId, GpuDevice};
use glam::{Mat4, Vec4};

use crate::builder::PassBuilder;
use crate::context::{ComputePassContext, RenderPassContext, RenderResources};
use crate::resource::VirtualResourceId;

use super::descriptors::{ComputeDispatchDesc, DrawMeshDesc, RendererListDesc};

/// Per-pass shader global values bound during a raster or compute pass.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PassGlobals {
    pub floats: Vec<(String, f32)>,
    pub vectors: Vec<(String, Vec4)>,
    pub matrices: Vec<(String, Mat4)>,
    pub textures: Vec<(String, VirtualResourceId)>,
}

impl PassGlobals {
    pub fn set_float(&mut self, name: &str, value: f32) {
        if let Some((_, existing)) = self.floats.iter_mut().find(|(k, _)| k == name) {
            *existing = value;
        } else {
            self.floats.push((name.to_owned(), value));
        }
    }

    pub fn set_vector(&mut self, name: &str, value: Vec4) {
        if let Some((_, existing)) = self.vectors.iter_mut().find(|(k, _)| k == name) {
            *existing = value;
        } else {
            self.vectors.push((name.to_owned(), value));
        }
    }

    pub fn set_matrix(&mut self, name: &str, value: Mat4) {
        if let Some((_, existing)) = self.matrices.iter_mut().find(|(k, _)| k == name) {
            *existing = value;
        } else {
            self.matrices.push((name.to_owned(), value));
        }
    }

    pub fn set_texture(&mut self, name: &str, texture: VirtualResourceId) {
        if let Some((_, existing)) = self.textures.iter_mut().find(|(k, _)| k == name) {
            *existing = texture;
        } else {
            self.textures.push((name.to_owned(), texture));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.floats.is_empty() && self.vectors.is_empty() && self.matrices.is_empty() && self.textures.is_empty()
    }
}

/// Per-pass shader keyword overrides active during a raster or compute pass.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PassKeywords {
    pub entries: Vec<(String, bool)>,
}

impl PassKeywords {
    pub fn set(&mut self, name: &str, enabled: bool) {
        if let Some((_, existing)) = self.entries.iter_mut().find(|(k, _)| k == name) {
            *existing = enabled;
        } else {
            self.entries.push((name.to_owned(), enabled));
        }
    }

    pub fn is_enabled(&self, name: &str) -> Option<bool> {
        self.entries
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, enabled)| *enabled)
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Execution payload for a fullscreen material blit.
pub struct RenderGraphBlitInvocation<'a> {
    pub source: VirtualResourceId,
    pub destination: VirtualResourceId,
    /// A linear factor.
    pub tint: Color,
    pub material: AssetId,
    pub pass_index: u32,
    pub globals: &'a PassGlobals,
    pub keywords: &'a PassKeywords,
}

/// Execution payload for drawing a [`RendererListDesc`].
pub struct RenderGraphRendererListInvocation<'a> {
    pub desc: &'a RendererListDesc,
    pub color_targets: &'a [VirtualResourceId],
    pub depth_target: Option<VirtualResourceId>,
    pub globals: &'a PassGlobals,
    pub keywords: &'a PassKeywords,
}

/// Execution payload for drawing a single mesh via [`DrawMeshDesc`].
pub struct RenderGraphDrawMeshInvocation<'a> {
    pub desc: &'a DrawMeshDesc,
    pub color_targets: &'a [VirtualResourceId],
    pub depth_target: Option<VirtualResourceId>,
    pub globals: &'a PassGlobals,
    pub keywords: &'a PassKeywords,
}

/// Execution payload for dispatching a compute shader via [`ComputeDispatchDesc`].
pub struct RenderGraphComputeInvocation<'a> {
    pub desc: &'a ComputeDispatchDesc,
    pub texture_reads: &'a [VirtualResourceId],
    /// The pass's storage texture writes, each with the name of its graph
    /// texture.
    pub texture_writes: &'a [(String, VirtualResourceId)],
    pub buffer_reads: &'a [VirtualResourceId],
    pub buffer_writes: &'a [VirtualResourceId],
    pub globals: &'a PassGlobals,
    pub keywords: &'a PassKeywords,
}

/// Engine-only backend installed by `acacia-material` to execute material blits,
/// renderer lists, and single-mesh draws declared on [`crate::RenderGraph`].
pub trait RenderGraphMaterialExecutorBackend: Send + Sync + 'static {
    /// Declare additional graph dependencies needed before drawing `desc` (e.g.
    /// lighting buffers, skinned vertex buffers, or GPU culling compaction buffers).
    fn prepare_renderer_list(
        &self,
        _builder: &mut PassBuilder<'_>,
        _desc: &RendererListDesc,
    ) -> Option<Box<dyn Any + Send + Sync>> {
        None
    }

    fn draw_renderer_list(
        &self,
        ctx: &mut RenderPassContext<'_>,
        world: &World,
        resources: &RenderResources<'_>,
        invocation: &RenderGraphRendererListInvocation<'_>,
        prepared: Option<&(dyn Any + Send + Sync)>,
    );

    fn draw_mesh(
        &self,
        ctx: &mut RenderPassContext<'_>,
        world: &World,
        resources: &RenderResources<'_>,
        invocation: &RenderGraphDrawMeshInvocation<'_>,
    );

    fn draw_fullscreen_blit(
        &self,
        ctx: &mut RenderPassContext<'_>,
        world: &World,
        resources: &RenderResources<'_>,
        invocation: &RenderGraphBlitInvocation<'_>,
    );
}

/// ECS resource holding the active [`RenderGraphMaterialExecutorBackend`].
#[derive(Clone)]
pub struct RenderGraphMaterialExecutor {
    backend: Arc<dyn RenderGraphMaterialExecutorBackend>,
}

impl Resource for RenderGraphMaterialExecutor {}

impl RenderGraphMaterialExecutor {
    pub fn new(backend: Arc<dyn RenderGraphMaterialExecutorBackend>) -> Self {
        Self { backend }
    }

    pub fn prepare_renderer_list(
        &self,
        builder: &mut PassBuilder<'_>,
        desc: &RendererListDesc,
    ) -> Option<Box<dyn Any + Send + Sync>> {
        self.backend.prepare_renderer_list(builder, desc)
    }

    pub fn draw_renderer_list(
        &self,
        ctx: &mut RenderPassContext<'_>,
        world: &World,
        resources: &RenderResources<'_>,
        invocation: &RenderGraphRendererListInvocation<'_>,
        prepared: Option<&(dyn Any + Send + Sync)>,
    ) {
        self.backend
            .draw_renderer_list(ctx, world, resources, invocation, prepared);
    }

    pub fn draw_mesh(
        &self,
        ctx: &mut RenderPassContext<'_>,
        world: &World,
        resources: &RenderResources<'_>,
        invocation: &RenderGraphDrawMeshInvocation<'_>,
    ) {
        self.backend.draw_mesh(ctx, world, resources, invocation);
    }

    pub fn draw_fullscreen_blit(
        &self,
        ctx: &mut RenderPassContext<'_>,
        world: &World,
        resources: &RenderResources<'_>,
        invocation: &RenderGraphBlitInvocation<'_>,
    ) {
        self.backend.draw_fullscreen_blit(ctx, world, resources, invocation);
    }
}

/// Engine-only backend installed by `acacia-post` so tint-free blits into the
/// frame output reuse the swapchain-aware composite pipeline (including sRGB
/// encoding on linear surfaces and native output viewport/scissor rects).
pub trait RenderGraphCompositeBlitBackend: Send + Sync + 'static {
    #[allow(clippy::too_many_arguments)]
    fn try_blit(
        &self,
        ctx: &mut RenderPassContext<'_>,
        world: &World,
        resources: &RenderResources<'_>,
        source: VirtualResourceId,
        destination: VirtualResourceId,
        native_output_rect: (u32, u32, u32, u32),
        output_upscale: crate::driver::OutputUpscale,
    ) -> bool;
}

/// ECS resource holding the active [`RenderGraphCompositeBlitBackend`].
#[derive(Clone)]
pub struct RenderGraphCompositeBlitHook {
    backend: Arc<dyn RenderGraphCompositeBlitBackend>,
}

impl Resource for RenderGraphCompositeBlitHook {}

impl RenderGraphCompositeBlitHook {
    pub fn new(backend: Arc<dyn RenderGraphCompositeBlitBackend>) -> Self {
        Self { backend }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn try_blit(
        &self,
        ctx: &mut RenderPassContext<'_>,
        world: &World,
        resources: &RenderResources<'_>,
        source: VirtualResourceId,
        destination: VirtualResourceId,
        native_output_rect: (u32, u32, u32, u32),
        output_upscale: crate::driver::OutputUpscale,
    ) -> bool {
        self.backend.try_blit(
            ctx,
            world,
            resources,
            source,
            destination,
            native_output_rect,
            output_upscale,
        )
    }
}

/// Engine-only backend installed by `acacia-gpu` (`compute` feature) to import
/// `ComputeBuffer`s and dispatch compute shaders inside [`crate::RenderGraph`] passes.
pub trait RenderGraphComputeBackend: Send + Sync + 'static {
    fn ensure_gpu_buffer(
        &self,
        world: &mut World,
        handle_bits: u64,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
    ) -> Option<GpuBufferId>;

    fn dispatch(
        &self,
        ctx: &mut ComputePassContext<'_>,
        world: &World,
        resources: &RenderResources<'_>,
        invocation: &RenderGraphComputeInvocation<'_>,
    );
}

/// ECS resource holding the active [`RenderGraphComputeBackend`].
#[derive(Clone)]
pub struct RenderGraphComputeBridge {
    backend: Arc<dyn RenderGraphComputeBackend>,
}

impl Resource for RenderGraphComputeBridge {}

impl RenderGraphComputeBridge {
    pub fn new(backend: Arc<dyn RenderGraphComputeBackend>) -> Self {
        Self { backend }
    }

    pub fn ensure_gpu_buffer(
        &self,
        world: &mut World,
        handle_bits: u64,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
    ) -> Option<GpuBufferId> {
        self.backend.ensure_gpu_buffer(world, handle_bits, gpu, buffers)
    }

    pub fn dispatch(
        &self,
        ctx: &mut ComputePassContext<'_>,
        world: &World,
        resources: &RenderResources<'_>,
        invocation: &RenderGraphComputeInvocation<'_>,
    ) {
        self.backend.dispatch(ctx, world, resources, invocation);
    }
}
