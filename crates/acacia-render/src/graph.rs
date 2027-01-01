mod packed_color;
mod rollback;

use std::collections::HashMap;
use std::sync::Arc;

use acacia_ecs::schedule::ReadyExecutor;
use acacia_ecs::{Resource, World};
use acacia_gpu::GpuTextureId;
#[cfg(test)]
use acacia_rhi::{BufferUsages, TextureFormat};
use acacia_rhi::{Color, LoadOp};

use crate::builder::PassBuilder;
use crate::compile::CompiledGraph;
use crate::context::{ComputePassContext, RenderPassContext, RenderResources};
use crate::error::RenderGraphError;
use crate::execute::PassJob;
use crate::pass::{PassDescriptor, PassId, PassKind};
use crate::resource::{VirtualResource, VirtualResourceDesc, VirtualResourceId};

pub type RenderExecuteFn = Box<dyn FnOnce(&mut RenderPassContext, &RenderResources) + Send + Sync>;
pub type ComputeExecuteFn = Box<dyn FnOnce(&mut ComputePassContext, &RenderResources) + Send + Sync>;

/// Execute callback type for render passes that also receive ECS world access.
pub type RenderExecuteWithWorldFn = Box<dyn FnOnce(&mut RenderPassContext, &World, &RenderResources) + Send + Sync>;
/// Execute callback type for compute passes that also receive ECS world access.
pub type ComputeExecuteWithWorldFn = Box<dyn FnOnce(&mut ComputePassContext, &World, &RenderResources) + Send + Sync>;

pub(crate) struct CompiledGraphCache {
    pub(crate) signature: u64,
    pub(crate) compiled: Arc<CompiledGraph>,
}

/// The `Camera2D` layer composited into a non-2D output so overlay passes
/// draw 2D gizmos through that camera's projection, viewport and layer mask.
#[cfg(feature = "immediate")]
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Layer2DView {
    pub(crate) view_projection: glam::Mat4,
    pub(crate) viewport: crate::CameraViewport,
    pub(crate) culling_mask: u32,
}

/// How the graph's color attachments start where a pass sets no clear of
/// its own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ColorStart {
    /// Every attachment clears to the color.
    Clear(Color),
    /// The imported attachments keep what they hold, as an output other
    /// views share, even where a pass sets a clear of its own; the textures
    /// the graph allocates, which hold nothing to keep, clear to the color.
    ClearAllocated(Color),
    /// No authored background; imports load while fresh scratch initializes.
    LoadImported,
    /// Every attachment keeps what it holds.
    Load,
}

/// A frame render graph: an explicit DAG of render and compute passes with
/// declared inputs/outputs, rebuilt each frame.
pub struct RhiRenderGraph {
    pub(crate) passes: Vec<PassDescriptor>,
    pub(crate) scheduled_features: Vec<&'static str>,
    pub(crate) resources: Vec<VirtualResource>,
    pub(crate) resource_names: HashMap<String, VirtualResourceId>,
    pub(crate) output: Option<VirtualResourceId>,
    /// The texture a pass last published as the scene colour, if any. See
    /// [`RhiRenderGraph::scene_color`].
    pub(crate) scene_color: Option<VirtualResourceId>,
    pub(crate) render_callbacks: HashMap<PassId, RenderExecuteFn>,
    pub(crate) compute_callbacks: HashMap<PassId, ComputeExecuteFn>,
    pub(crate) render_world_callbacks: HashMap<PassId, RenderExecuteWithWorldFn>,
    pub(crate) compute_world_callbacks: HashMap<PassId, ComputeExecuteWithWorldFn>,
    pub(crate) viewport_x: u32,
    pub(crate) viewport_y: u32,
    pub(crate) viewport_width: u32,
    pub(crate) viewport_height: u32,
    pub(crate) native_output_rect: (u32, u32, u32, u32),
    pub(crate) output_upscale: crate::driver::OutputUpscale,
    pub(crate) sample_count: u32,
    pub(crate) color_start: ColorStart,
    pub(crate) clear_depth: bool,
    /// Whether the graph is a frame graph: it has no output and keeps
    /// every pass.
    pub(crate) frame_scoped: bool,
    /// Whether a 2D pass already drew world-space UI interleaved with 2D items.
    pub(crate) world_ui_interleaved: bool,
    /// Whether a 2D or world-UI pass already drew world-space text entries.
    pub(crate) world_text_interleaved: bool,
    /// The `Camera2D` layer composited into this output, if any.
    #[cfg(feature = "immediate")]
    pub(crate) layer_2d_view: Option<Layer2DView>,
    /// Textures the graph keeps once it has run, by name.
    pub(crate) kept: Vec<String>,
    /// Graph-owned textures kept under explicit history key names.
    pub(crate) kept_aliases: Vec<(String, VirtualResourceId)>,
    /// What the last run kept, until the caller takes it.
    pub(crate) kept_textures: Vec<(String, GpuTextureId)>,
    pub(crate) compiled_cache: Vec<CompiledGraphCache>,
    pub(crate) recording_executor: ReadyExecutor<PassJob, acacia_gpu::api::CommandBuffer>,
}

impl Resource for RhiRenderGraph {}

impl RhiRenderGraph {
    pub fn new(viewport_width: u32, viewport_height: u32) -> Self {
        Self {
            passes: Vec::new(),
            scheduled_features: Vec::new(),
            resources: Vec::new(),
            resource_names: HashMap::new(),
            output: None,
            scene_color: None,
            render_callbacks: HashMap::new(),
            compute_callbacks: HashMap::new(),
            render_world_callbacks: HashMap::new(),
            compute_world_callbacks: HashMap::new(),
            viewport_x: 0,
            viewport_y: 0,
            viewport_width,
            viewport_height,
            native_output_rect: (0, 0, viewport_width, viewport_height),
            output_upscale: crate::driver::OutputUpscale::FULL_LINEAR,
            sample_count: 1,
            color_start: ColorStart::Clear(Color::BLACK),
            clear_depth: true,
            frame_scoped: false,
            world_ui_interleaved: false,
            world_text_interleaved: false,
            #[cfg(feature = "immediate")]
            layer_2d_view: None,
            kept: Vec::new(),
            kept_aliases: Vec::new(),
            kept_textures: Vec::new(),
            compiled_cache: Vec::new(),
            recording_executor: ReadyExecutor::default(),
        }
    }

    /// A frame graph, run once each frame before its outputs: it has no
    /// output and keeps every pass, as what its passes make leaves it in
    /// textures and buffers they import. See
    /// [`AcaciaRenderFeature::build_frame`](crate::AcaciaRenderFeature::build_frame).
    pub fn frame_scoped(viewport_width: u32, viewport_height: u32) -> Self {
        Self {
            frame_scoped: true,
            ..Self::new(viewport_width, viewport_height)
        }
    }

    /// Whether this is a frame graph, which keeps every pass.
    pub fn is_frame_scoped(&self) -> bool {
        self.frame_scoped
    }

    /// Record that a 2D pass already drew world-space UI interleaved with 2D items.
    pub fn mark_world_ui_interleaved(&mut self) {
        self.world_ui_interleaved = true;
    }

    /// Whether a 2D pass already drew world-space UI for this graph.
    pub fn is_world_ui_interleaved(&self) -> bool {
        self.world_ui_interleaved
    }

    /// Record that a 2D or world-UI pass already drew world-space text entries.
    pub fn mark_world_text_interleaved(&mut self) {
        self.world_text_interleaved = true;
    }

    /// Whether a 2D or world-UI pass already drew world-space text for this graph.
    pub fn is_world_text_interleaved(&self) -> bool {
        self.world_text_interleaved
    }

    /// Record the 2D camera layer composited into this output so overlay passes
    /// draw 2D gizmos through its projection, viewport and culling mask.
    pub fn set_layer_2d_view(
        &mut self,
        view_projection: glam::Mat4,
        viewport: crate::CameraViewport,
        culling_mask: u32,
    ) {
        #[cfg(feature = "immediate")]
        {
            self.layer_2d_view = Some(Layer2DView {
                view_projection,
                viewport,
                culling_mask,
            });
        }
        #[cfg(not(feature = "immediate"))]
        {
            let _ = (view_projection, viewport, culling_mask);
        }
    }

    #[cfg(feature = "immediate")]
    pub(crate) fn layer_2d_view(&self) -> Option<Layer2DView> {
        self.layer_2d_view
    }

    /// Add a render pass. The callback configures the pass's resource declarations
    /// and optionally sets an execute callback via the `PassBuilder`.
    pub fn add_pass(&mut self, name: &str, setup: impl FnOnce(&mut PassBuilder)) -> PassId {
        let pass_id = PassId(self.passes.len() as u32);
        self.passes
            .push(PassDescriptor::new(name.to_string(), PassKind::Render));
        let mut builder = PassBuilder { graph: self, pass_id };
        setup(&mut builder);
        pass_id
    }

    /// Fallible variant of `add_pass`.
    ///
    /// If pass setup returns an error, resources, pass declarations, and
    /// callbacks created by the failed setup are rolled back.
    pub fn try_add_pass(
        &mut self,
        name: &str,
        setup: impl FnOnce(&mut PassBuilder) -> Result<(), RenderGraphError>,
    ) -> Result<PassId, RenderGraphError> {
        self.try_add_pass_with_kind(name, PassKind::Render, setup)
    }

    /// Add a compute pass. Similar to `add_pass` but creates a compute pipeline pass.
    pub fn add_compute_pass(&mut self, name: &str, setup: impl FnOnce(&mut PassBuilder)) -> PassId {
        let pass_id = PassId(self.passes.len() as u32);
        self.passes
            .push(PassDescriptor::new(name.to_string(), PassKind::Compute));
        let mut builder = PassBuilder { graph: self, pass_id };
        setup(&mut builder);
        pass_id
    }

    /// Fallible variant of `add_compute_pass`.
    ///
    /// If pass setup returns an error, resources, pass declarations, and
    /// callbacks created by the failed setup are rolled back.
    pub fn try_add_compute_pass(
        &mut self,
        name: &str,
        setup: impl FnOnce(&mut PassBuilder) -> Result<(), RenderGraphError>,
    ) -> Result<PassId, RenderGraphError> {
        self.try_add_pass_with_kind(name, PassKind::Compute, setup)
    }

    /// Import an external texture (e.g., swapchain surface) into the graph.
    /// The handle must reference a valid texture in the `TextureStore`.
    pub fn import_texture(&mut self, name: &str, handle: GpuTextureId) -> VirtualResourceId {
        self.try_import_texture(name, handle)
            .unwrap_or_else(|_| panic!("duplicate resource name: \"{name}\""))
    }

    /// Fallible variant of `import_texture`.
    pub fn try_import_texture(
        &mut self,
        name: &str,
        handle: GpuTextureId,
    ) -> Result<VirtualResourceId, RenderGraphError> {
        if self.resource_names.contains_key(name) {
            return Err(RenderGraphError::DuplicateResource(name.to_string()));
        }
        let id = VirtualResourceId(self.resources.len() as u32);
        self.resources.push(VirtualResource {
            name: name.to_string(),
            desc: VirtualResourceDesc::ImportedTexture { handle },
            writer: None,
            writers: Vec::new(),
            readers: Vec::new(),
            packed_alpha: None,
            packed_color: None,
        });
        self.resource_names.insert(name.to_string(), id);
        Ok(id)
    }

    /// Import immutable data whose GPU allocation is retained across graphs.
    pub fn import_buffer(&mut self, name: &str, buffer: Arc<crate::PersistentBuffer>) -> VirtualResourceId {
        self.try_import_buffer(name, buffer)
            .unwrap_or_else(|_| panic!("duplicate resource name: \"{name}\""))
    }

    pub fn try_import_buffer(
        &mut self,
        name: &str,
        buffer: Arc<crate::PersistentBuffer>,
    ) -> Result<VirtualResourceId, RenderGraphError> {
        if self.resource_names.contains_key(name) {
            return Err(RenderGraphError::DuplicateResource(name.to_string()));
        }
        let id = VirtualResourceId(self.resources.len() as u32);
        self.resources.push(VirtualResource {
            name: name.to_string(),
            desc: VirtualResourceDesc::ImportedBuffer { buffer },
            writer: None,
            writers: Vec::new(),
            readers: Vec::new(),
            packed_alpha: None,
            packed_color: None,
        });
        self.resource_names.insert(name.to_string(), id);
        Ok(id)
    }

    /// Declare which resource is the final output of the graph (typically the swapchain).
    pub fn set_output(&mut self, name: &str) {
        self.try_set_output(name)
            .unwrap_or_else(|_| panic!("output resource \"{name}\" not found in graph"));
    }

    /// Fallible variant of `set_output`.
    pub fn try_set_output(&mut self, name: &str) -> Result<(), RenderGraphError> {
        let id = *self
            .resource_names
            .get(name)
            .ok_or_else(|| RenderGraphError::ResourceNotFound(name.to_string()))?;
        self.output = Some(id);
        Ok(())
    }

    /// Reset the graph for a new frame. Clears all passes, resources, and callbacks.
    pub fn clear(&mut self) {
        self.passes.clear();
        self.scheduled_features.clear();
        self.resources.clear();
        self.resource_names.clear();
        self.output = None;
        self.scene_color = None;
        self.render_callbacks.clear();
        self.compute_callbacks.clear();
        self.render_world_callbacks.clear();
        self.compute_world_callbacks.clear();
        self.kept.clear();
        self.kept_aliases.clear();
        self.output_upscale = crate::driver::OutputUpscale::FULL_LINEAR;
        self.world_ui_interleaved = false;
        self.world_text_interleaved = false;
        #[cfg(feature = "immediate")]
        {
            self.layer_2d_view = None;
        }
    }

    /// Keep a graph-allocated texture resource under `history_name` once the graph has run.
    pub(crate) fn keep_texture_as(
        &mut self,
        history_name: &str,
        id: VirtualResourceId,
    ) -> Result<(), RenderGraphError> {
        let Some(resource) = self.resources.get(id.0 as usize) else {
            return Err(RenderGraphError::InvalidHandle);
        };
        if !matches!(resource.desc, VirtualResourceDesc::Texture { .. }) {
            return Err(RenderGraphError::IncompatibleTarget {
                target: resource.name.clone(),
                reason: "only graph-allocated textures can be kept as view history",
            });
        }
        if self
            .kept_aliases
            .iter()
            .any(|(existing_name, existing_id)| *existing_id == id && existing_name != history_name)
        {
            return Err(RenderGraphError::IncompatibleTarget {
                target: resource.name.clone(),
                reason: "texture is already kept under another history name",
            });
        }
        if let Some(entry) = self
            .kept_aliases
            .iter_mut()
            .find(|(existing_name, _)| existing_name == history_name)
        {
            entry.1 = id;
        } else {
            self.kept_aliases.push((history_name.to_owned(), id));
        }
        Ok(())
    }

    /// Pre-declare a virtual resource before any pass writes it.
    pub(crate) fn declare_virtual_resource(
        &mut self,
        name: &str,
        desc: VirtualResourceDesc,
    ) -> Result<VirtualResourceId, RenderGraphError> {
        if self.resource_names.contains_key(name) {
            return Err(RenderGraphError::DuplicateResource(name.to_string()));
        }
        let id = VirtualResourceId(self.resources.len() as u32);
        self.resources.push(VirtualResource {
            name: name.to_string(),
            desc,
            writer: None,
            writers: Vec::new(),
            readers: Vec::new(),
            packed_alpha: None,
            packed_color: None,
        });
        self.resource_names.insert(name.to_string(), id);
        Ok(id)
    }

    /// Keep the texture `name` once the graph has run, as history for the
    /// next frame of the view the graph renders, which reads it through
    /// [`CurrentViewHistory::texture`](crate::CurrentViewHistory::texture).
    /// Only a texture the graph allocates can be kept.
    pub fn keep_texture(&mut self, name: &str) {
        if !self.kept.iter().any(|kept| kept == name) {
            self.kept.push(name.to_owned());
        }
    }

    /// Take the textures the last run kept, by name. The caller owns them
    /// and returns them to the texture pool; what is not taken goes back
    /// to it when the graph next runs.
    pub fn take_kept_textures(&mut self) -> Vec<(String, GpuTextureId)> {
        std::mem::take(&mut self.kept_textures)
    }

    /// Update viewport dimensions (e.g., on window resize).
    pub fn set_viewport(&mut self, width: u32, height: u32) {
        self.set_viewport_rect(0, 0, width, height);
    }

    /// Update viewport origin and dimensions in pixels.
    pub fn set_viewport_rect(&mut self, x: u32, y: u32, width: u32, height: u32) {
        self.viewport_x = x;
        self.viewport_y = y;
        self.viewport_width = width.max(1);
        self.viewport_height = height.max(1);
    }

    pub fn set_native_output_rect(&mut self, x: u32, y: u32, width: u32, height: u32) {
        self.native_output_rect = (x, y, width.max(1), height.max(1));
    }

    pub fn set_output_upscale(&mut self, upscale: crate::driver::OutputUpscale) {
        self.output_upscale = upscale;
    }

    pub fn output_upscale(&self) -> crate::driver::OutputUpscale {
        self.output_upscale
    }

    /// Crops `view_projection` to [`Self::output_upscale`]'s visible source
    /// rectangle for passes drawing directly into the graph output.
    pub fn output_view_projection(&self, view_projection: glam::Mat4) -> glam::Mat4 {
        self.output_upscale.crop_view_projection(view_projection)
    }

    /// Configure the render-pass sample count for graph-managed attachments.
    pub fn set_sample_count(&mut self, sample_count: u32) {
        assert!(
            matches!(sample_count, 1 | 2 | 4 | 8),
            "sample_count must be one of 1, 2, 4, or 8, found {sample_count}"
        );
        self.sample_count = sample_count;
    }

    /// Current render-pass sample count.
    pub fn sample_count(&self) -> u32 {
        self.sample_count
    }

    /// Current viewport rectangle in pixels.
    pub fn viewport_rect(&self) -> (u32, u32, u32, u32) {
        (
            self.viewport_x,
            self.viewport_y,
            self.viewport_width,
            self.viewport_height,
        )
    }

    pub fn native_output_rect(&self) -> (u32, u32, u32, u32) {
        self.native_output_rect
    }

    /// Current viewport x origin in pixels.
    pub fn viewport_x(&self) -> u32 {
        self.viewport_x
    }

    /// Current viewport y origin in pixels.
    pub fn viewport_y(&self) -> u32 {
        self.viewport_y
    }

    /// Current viewport width in pixels.
    pub fn viewport_width(&self) -> u32 {
        self.viewport_width
    }

    /// Current viewport height in pixels.
    pub fn viewport_height(&self) -> u32 {
        self.viewport_height
    }

    /// Update the clear color used for render pass color attachments. A
    /// graph keeping its imported attachments still keeps them.
    pub fn set_clear_color(&mut self, color: Color) {
        self.color_start = match self.color_start {
            ColorStart::ClearAllocated(_) | ColorStart::LoadImported => ColorStart::ClearAllocated(color),
            ColorStart::Clear(_) | ColorStart::Load => ColorStart::Clear(color),
        };
    }

    /// Preserve existing color attachment contents instead of clearing.
    pub fn set_color_load(&mut self) {
        self.color_start = ColorStart::Load;
    }

    /// Preserve what the imported color attachments hold and clear the
    /// textures the graph allocates to `color`. A pass clears the whole of
    /// its attachment, so an output whose native rect covers only part of
    /// its texture keeps it, and with it the pixels other outputs drew
    /// around it.
    pub fn set_allocated_color_clear(&mut self, color: Color) {
        self.color_start = ColorStart::ClearAllocated(color);
    }

    /// The output's authored background, if any. A background-free output
    /// still initializes fresh scratch; query the attachment load policy to
    /// distinguish that from an explicit request to load every attachment.
    pub fn color_clear(&self) -> Option<Color> {
        match self.color_start {
            ColorStart::Clear(color) | ColorStart::ClearAllocated(color) => Some(color),
            ColorStart::Load | ColorStart::LoadImported => None,
        }
    }

    /// Whether a pass drawing into the color output `name` without reading
    /// it clears it.
    pub fn clears_color(&self, name: &str) -> bool {
        match self.color_start {
            ColorStart::Clear(_) => true,
            ColorStart::ClearAllocated(_) | ColorStart::LoadImported => self.imported_texture(name).is_none(),
            ColorStart::Load => false,
        }
    }

    /// How `pass` starts its color output `resource`: it loads what an
    /// earlier writer left there when it reads it, or when the resource is
    /// an imported texture the graph keeps, else applies its clear.
    pub(crate) fn color_load(&self, pass: PassId, resource: VirtualResourceId) -> LoadOp<Color> {
        let desc = &self.passes[pass.0 as usize];
        let imported = matches!(
            self.resources[resource.0 as usize].desc,
            VirtualResourceDesc::ImportedTexture { .. } | VirtualResourceDesc::PendingRuntimeRenderTexture { .. }
        );
        let graph_clear = match self.color_start {
            ColorStart::ClearAllocated(_) | ColorStart::LoadImported if imported => {
                return LoadOp::Load;
            }
            ColorStart::Clear(color) | ColorStart::ClearAllocated(color) => Some(color),
            ColorStart::LoadImported => Some(Color::BLACK),
            ColorStart::Load => None,
        };
        if desc.reads.contains(&resource) {
            return LoadOp::Load;
        }
        let default_clear = match self.resources[resource.0 as usize].desc {
            VirtualResourceDesc::Texture {
                default_clear_color, ..
            } => default_clear_color,
            _ => None,
        };
        desc.color_clear(resource)
            .or(default_clear)
            .or(graph_clear)
            .map(|clear| {
                self.resources[resource.0 as usize]
                    .packed_color
                    .map_or(clear, |inputs| packed_color::clear(clear, inputs.kind))
            })
            .map_or(LoadOp::Load, LoadOp::Clear)
    }

    /// Preserve depth reads; otherwise clear scratch depth and explicit clear requests.
    pub(crate) fn depth_load(&self, pass: PassId, resource: VirtualResourceId) -> LoadOp<f32> {
        let desc = &self.passes[pass.0 as usize];
        let imported = matches!(
            self.resources[resource.0 as usize].desc,
            VirtualResourceDesc::ImportedTexture { .. } | VirtualResourceDesc::PendingRuntimeRenderTexture { .. }
        );
        if desc.reads.contains(&resource) {
            LoadOp::Load
        } else if desc.clear_depth {
            LoadOp::Clear(desc.depth_clear_value)
        } else if imported && !self.clear_depth {
            LoadOp::Load
        } else {
            LoadOp::Clear(1.0)
        }
    }

    /// Whether the pass drawing into `resource` after `pass` loads what
    /// `pass` leaves there. A multisampled attachment that `pass` resolves
    /// must then keep its samples instead of discarding them.
    pub(crate) fn next_color_writer_loads(&self, pass: PassId, resource: VirtualResourceId) -> bool {
        self.color_writers(resource)
            .skip_while(|&writer| writer != pass)
            .nth(1)
            .is_some_and(|next| matches!(self.color_load(next, resource), LoadOp::Load))
    }

    /// Whether a reader before the next overwrite needs these actual samples.
    pub(crate) fn color_samples_needed_after(&self, writer: PassId, resource: VirtualResourceId) -> bool {
        let next = self
            .color_writers(resource)
            .skip_while(|&pass| pass != writer)
            .nth(1)
            .map_or(u32::MAX, |pass| pass.0);
        let nearest_alpha = self.resources[resource.0 as usize].packed_alpha.is_some()
            || self.resources[resource.0 as usize].packed_color.is_some();
        self.passes
            .iter()
            .enumerate()
            .skip(writer.0 as usize + 1)
            .take_while(|(index, _)| *index as u32 <= next)
            .any(|(_, pass)| {
                pass.sampled_multisampled.contains(&resource) || (nearest_alpha && pass.sampled.contains(&resource))
            })
    }

    /// Whether any pass drawing into `resource` loads it instead of
    /// clearing it.
    pub(crate) fn loads_color(&self, resource: VirtualResourceId) -> bool {
        self.color_writers(resource)
            .any(|writer| matches!(self.color_load(writer, resource), LoadOp::Load))
    }

    /// The passes drawing into `resource` as a color attachment, in the
    /// order they run.
    fn color_writers(&self, resource: VirtualResourceId) -> impl Iterator<Item = PassId> + '_ {
        self.resources[resource.0 as usize]
            .writers
            .iter()
            .copied()
            .filter(move |writer| self.passes[writer.0 as usize].color_outputs.contains(&resource))
    }

    /// Configure imported-depth clears; fresh graph-owned depth always initializes.
    pub fn set_depth_clear(&mut self, clear: bool) {
        self.clear_depth = clear;
    }

    /// Whether the output requests an initial clear of imported depth.
    pub fn clear_depth(&self) -> bool {
        self.clear_depth
    }

    /// Whether a feature will build passes for this particular output.
    pub fn schedules_feature(&self, id: &str) -> bool {
        self.scheduled_features.contains(&id)
    }

    pub fn pass_count(&self) -> usize {
        self.passes.len()
    }

    pub fn resource_count(&self) -> usize {
        self.resources.len()
    }

    /// Check whether a named resource exists in the graph.
    pub fn has_resource(&self, name: &str) -> bool {
        self.resource_names.contains_key(name)
    }

    /// Pass at `index` in declaration order.
    pub fn pass(&self, index: usize) -> Option<&PassDescriptor> {
        self.passes.get(index)
    }

    /// Virtual resource registered under `name`.
    pub fn resource_id(&self, name: &str) -> Option<VirtualResourceId> {
        self.resource_names.get(name).copied()
    }

    /// Texture imported under `name`, if that resource is an import.
    pub fn imported_texture(&self, name: &str) -> Option<GpuTextureId> {
        let id = self.resource_names.get(name)?;
        match self.resources.get(id.0 as usize)?.desc {
            VirtualResourceDesc::ImportedTexture { handle } => Some(handle),
            _ => None,
        }
    }

    fn try_add_pass_with_kind(
        &mut self,
        name: &str,
        kind: PassKind,
        setup: impl FnOnce(&mut PassBuilder) -> Result<(), RenderGraphError>,
    ) -> Result<PassId, RenderGraphError> {
        let rollback = self.capture_rollback();
        let pass_id = PassId(self.passes.len() as u32);
        self.passes.push(PassDescriptor::new(name.to_string(), kind));

        let setup_result = {
            let mut builder = PassBuilder { graph: self, pass_id };
            setup(&mut builder)
        };

        if let Err(err) = setup_result {
            self.rollback_to(rollback);
            return Err(err);
        }

        Ok(pass_id)
    }
}

#[cfg(test)]
#[path = "tests/graph/mod.rs"]
mod tests;
