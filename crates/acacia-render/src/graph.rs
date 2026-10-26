use std::collections::HashMap;
use std::sync::Arc;

use acacia_ecs::{Resource, World};
#[cfg(test)]
use acacia_gpu::{BufferUsages, TextureFormat};
use acacia_gpu::{Color, LoadOp, TextureHandle};

use crate::builder::PassBuilder;
use crate::compile::CompiledGraph;
use crate::context::{ComputePassContext, RenderPassContext, RenderResources};
use crate::error::RenderGraphError;
use crate::execute::{PassJob, ReadyExecutor};
use crate::pass::{PassDescriptor, PassId, PassKind};
use crate::resource::{VirtualResource, VirtualResourceDesc, VirtualResourceId};

pub type RenderExecuteFn = Box<dyn FnOnce(&mut RenderPassContext, &RenderResources) + Send + Sync>;
pub type ComputeExecuteFn =
    Box<dyn FnOnce(&mut ComputePassContext, &RenderResources) + Send + Sync>;

/// Execute callback type for render passes that also receive ECS world access.
pub type RenderExecuteWithWorldFn =
    Box<dyn FnOnce(&mut RenderPassContext, &World, &RenderResources) + Send + Sync>;
/// Execute callback type for compute passes that also receive ECS world access.
pub type ComputeExecuteWithWorldFn =
    Box<dyn FnOnce(&mut ComputePassContext, &World, &RenderResources) + Send + Sync>;

struct ResourceRollbackState {
    writer: Option<PassId>,
    writers_len: usize,
    readers_len: usize,
}

struct RenderGraphRollback {
    pass_count: usize,
    resource_count: usize,
    resource_states: Vec<ResourceRollbackState>,
    scene_color: Option<VirtualResourceId>,
}

pub(crate) struct CompiledGraphCache {
    pub(crate) signature: u64,
    pub(crate) compiled: Arc<CompiledGraph>,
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
pub struct RenderGraph {
    pub(crate) passes: Vec<PassDescriptor>,
    pub(crate) scheduled_features: Vec<&'static str>,
    pub(crate) resources: Vec<VirtualResource>,
    pub(crate) resource_names: HashMap<String, VirtualResourceId>,
    pub(crate) output: Option<VirtualResourceId>,
    /// The texture a pass last published as the scene colour, if any. See
    /// [`RenderGraph::scene_color`].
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
    pub(crate) sample_count: u32,
    pub(crate) color_start: ColorStart,
    pub(crate) clear_depth: bool,
    /// Whether the graph is a frame graph: it has no output and keeps
    /// every pass.
    pub(crate) frame_scoped: bool,
    /// Textures the graph keeps once it has run, by name.
    pub(crate) kept: Vec<String>,
    /// What the last run kept, until the caller takes it.
    pub(crate) kept_textures: Vec<(String, TextureHandle)>,
    pub(crate) compiled_cache: Option<CompiledGraphCache>,
    pub(crate) recording_executor: ReadyExecutor<PassJob, acacia_gpu::api::CommandBuffer>,
}

impl Resource for RenderGraph {}

impl RenderGraph {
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
            sample_count: 1,
            color_start: ColorStart::Clear(Color::BLACK),
            clear_depth: true,
            frame_scoped: false,
            kept: Vec::new(),
            kept_textures: Vec::new(),
            compiled_cache: None,
            recording_executor: ReadyExecutor::default(),
        }
    }

    /// A frame graph, run once each frame before its outputs: it has no
    /// output and keeps every pass, as what its passes make leaves it in
    /// textures and buffers they import. See
    /// [`RenderFeature::build_frame`](crate::RenderFeature::build_frame).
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

    /// Add a render pass. The callback configures the pass's resource declarations
    /// and optionally sets an execute callback via the `PassBuilder`.
    pub fn add_pass(&mut self, name: &str, setup: impl FnOnce(&mut PassBuilder)) -> PassId {
        let pass_id = PassId(self.passes.len() as u32);
        self.passes
            .push(PassDescriptor::new(name.to_string(), PassKind::Render));
        let mut builder = PassBuilder {
            graph: self,
            pass_id,
        };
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
        let mut builder = PassBuilder {
            graph: self,
            pass_id,
        };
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
    pub fn import_texture(&mut self, name: &str, handle: TextureHandle) -> VirtualResourceId {
        self.try_import_texture(name, handle)
            .unwrap_or_else(|_| panic!("duplicate resource name: \"{name}\""))
    }

    /// Fallible variant of `import_texture`.
    pub fn try_import_texture(
        &mut self,
        name: &str,
        handle: TextureHandle,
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
        });
        self.resource_names.insert(name.to_string(), id);
        Ok(id)
    }

    /// Import immutable data whose GPU allocation is retained across graphs.
    pub fn import_buffer(
        &mut self,
        name: &str,
        buffer: Arc<crate::PersistentBuffer>,
    ) -> VirtualResourceId {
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
    pub fn take_kept_textures(&mut self) -> Vec<(String, TextureHandle)> {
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
            ColorStart::ClearAllocated(_) | ColorStart::LoadImported => {
                ColorStart::ClearAllocated(color)
            }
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
            ColorStart::ClearAllocated(_) | ColorStart::LoadImported => {
                self.imported_texture(name).is_none()
            }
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
            VirtualResourceDesc::ImportedTexture { .. }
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
        desc.color_clear(resource)
            .or(graph_clear)
            .map_or(LoadOp::Load, LoadOp::Clear)
    }

    /// Initialize scratch depth; explicit clears precede imported/same-frame loads.
    pub(crate) fn depth_load(&self, pass: PassId, resource: VirtualResourceId) -> LoadOp<f32> {
        let desc = &self.passes[pass.0 as usize];
        let imported = matches!(
            self.resources[resource.0 as usize].desc,
            VirtualResourceDesc::ImportedTexture { .. }
        );
        if desc.clear_depth {
            LoadOp::Clear(1.0)
        } else if desc.reads.contains(&resource) || (imported && !self.clear_depth) {
            LoadOp::Load
        } else {
            LoadOp::Clear(1.0)
        }
    }

    /// Whether the pass drawing into `resource` after `pass` loads what
    /// `pass` leaves there. A multisampled attachment that `pass` resolves
    /// must then keep its samples instead of discarding them.
    pub(crate) fn next_color_writer_loads(
        &self,
        pass: PassId,
        resource: VirtualResourceId,
    ) -> bool {
        self.color_writers(resource)
            .skip_while(|&writer| writer != pass)
            .nth(1)
            .is_some_and(|next| matches!(self.color_load(next, resource), LoadOp::Load))
    }

    /// Whether a reader before the next overwrite needs these actual samples.
    pub(crate) fn color_samples_needed_after(
        &self,
        writer: PassId,
        resource: VirtualResourceId,
    ) -> bool {
        let next = self
            .color_writers(resource)
            .skip_while(|&pass| pass != writer)
            .nth(1)
            .map_or(u32::MAX, |pass| pass.0);
        let nearest_alpha = self.resources[resource.0 as usize].packed_alpha.is_some();
        self.passes
            .iter()
            .enumerate()
            .skip(writer.0 as usize + 1)
            .take_while(|(index, _)| *index as u32 <= next)
            .any(|(_, pass)| {
                pass.sampled_multisampled.contains(&resource)
                    || (nearest_alpha && pass.sampled.contains(&resource))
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
            .filter(move |writer| {
                self.passes[writer.0 as usize]
                    .color_outputs
                    .contains(&resource)
            })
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
    pub fn imported_texture(&self, name: &str) -> Option<TextureHandle> {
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
        self.passes
            .push(PassDescriptor::new(name.to_string(), kind));

        let setup_result = {
            let mut builder = PassBuilder {
                graph: self,
                pass_id,
            };
            setup(&mut builder)
        };

        if let Err(err) = setup_result {
            self.rollback_to(rollback);
            return Err(err);
        }

        Ok(pass_id)
    }

    fn capture_rollback(&self) -> RenderGraphRollback {
        RenderGraphRollback {
            pass_count: self.passes.len(),
            resource_count: self.resources.len(),
            resource_states: self
                .resources
                .iter()
                .map(|resource| ResourceRollbackState {
                    writer: resource.writer,
                    writers_len: resource.writers.len(),
                    readers_len: resource.readers.len(),
                })
                .collect(),
            scene_color: self.scene_color,
        }
    }

    fn rollback_to(&mut self, rollback: RenderGraphRollback) {
        self.passes.truncate(rollback.pass_count);

        for (resource, state) in self.resources.iter_mut().zip(rollback.resource_states) {
            resource.writer = state.writer;
            resource.writers.truncate(state.writers_len);
            resource.readers.truncate(state.readers_len);
        }

        self.resources.truncate(rollback.resource_count);
        self.resource_names
            .retain(|_, id| (id.0 as usize) < rollback.resource_count);
        if self
            .output
            .map(|id| id.0 as usize >= rollback.resource_count)
            .unwrap_or(false)
        {
            self.output = None;
        }
        self.scene_color = rollback.scene_color;

        self.render_callbacks
            .retain(|pass_id, _| (pass_id.0 as usize) < rollback.pass_count);
        self.compute_callbacks
            .retain(|pass_id, _| (pass_id.0 as usize) < rollback.pass_count);
        self.render_world_callbacks
            .retain(|pass_id, _| (pass_id.0 as usize) < rollback.pass_count);
        self.compute_world_callbacks
            .retain(|pass_id, _| (pass_id.0 as usize) < rollback.pass_count);
    }
}

#[cfg(test)]
#[path = "tests/graph/mod.rs"]
mod tests;
