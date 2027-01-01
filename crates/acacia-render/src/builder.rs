use acacia_ecs::World;
use acacia_rhi::{BufferUsages, Color, Extent3d, TextureDimension, TextureFormat};

use crate::context::{ComputePassContext, RenderPassContext, RenderResources};
use crate::error::RenderGraphError;
use crate::graph::RhiRenderGraph;
use crate::pass::{MultiviewConfig, PassId, PassKind, StencilPassConfig};
use crate::resource::{ResourceSizing, VirtualResourceDesc, VirtualResourceId};

mod depth_array;
mod packed_alpha;
mod packed_color;

/// Builder for declaring a pass's resource inputs and outputs.
///
/// Obtained from `RhiRenderGraph::add_pass()` or `RhiRenderGraph::add_compute_pass()`.
pub struct PassBuilder<'g> {
    pub(crate) graph: &'g mut RhiRenderGraph,
    pub(crate) pass_id: PassId,
}

impl<'g> PassBuilder<'g> {
    /// Declare effects on resources owned outside the graph.
    ///
    /// Keeps this pass and its inputs live and preserves its declaration order
    /// relative to other live passes, including during parallel recording.
    pub fn set_side_effect(&mut self) {
        self.graph.passes[self.pass_id.0 as usize].has_side_effects = true;
    }

    /// Declare a color attachment output at viewport resolution.
    pub fn write_color(&mut self, name: &str, format: TextureFormat) -> VirtualResourceId {
        self.write_color_sized(name, format, ResourceSizing::ViewportRelative(1.0))
    }

    /// Declare a color attachment output at viewport resolution that clears to
    /// `clear` instead of the graph's clear color. A pass that also reads the
    /// output still loads it.
    pub fn write_color_with_clear(&mut self, name: &str, format: TextureFormat, clear: Color) -> VirtualResourceId {
        let res_id = self.write_color_impl(name, format, ResourceSizing::ViewportRelative(1.0));
        self.graph.passes[self.pass_id.0 as usize]
            .color_clears
            .push((res_id, clear));
        res_id
    }

    /// Declare a color attachment output scaled relative to the viewport.
    pub fn write_color_scaled(&mut self, name: &str, format: TextureFormat, scale: f32) -> VirtualResourceId {
        self.write_color_sized(name, format, ResourceSizing::ViewportRelative(scale))
    }

    /// Declare a color attachment output with fixed pixel dimensions.
    pub fn write_color_fixed(
        &mut self,
        name: &str,
        format: TextureFormat,
        width: u32,
        height: u32,
    ) -> VirtualResourceId {
        self.write_color_sized(name, format, ResourceSizing::Fixed { width, height })
    }

    /// Declare a fixed-dimension color output clearing to `clear` on load.
    pub fn write_color_fixed_with_clear(
        &mut self,
        name: &str,
        format: TextureFormat,
        width: u32,
        height: u32,
        clear: Color,
    ) -> VirtualResourceId {
        let res_id = self.write_color_impl(name, format, ResourceSizing::Fixed { width, height });
        self.graph.passes[self.pass_id.0 as usize]
            .color_clears
            .push((res_id, clear));
        res_id
    }

    /// Declare a volume texture written by a compute pass.
    pub fn write_volume(
        &mut self,
        name: &str,
        format: TextureFormat,
        sizing: ResourceSizing,
        depth: u32,
    ) -> VirtualResourceId {
        assert!(
            matches!(self.graph.passes[self.pass_id.0 as usize].kind, PassKind::Compute),
            "volume textures are compute outputs"
        );
        assert!(depth > 0, "volume depth must be positive");
        let resource = self.get_or_create_texture(name, format, sizing, TextureDimension::D3, depth);
        self.graph.passes[self.pass_id.0 as usize].color_outputs.push(resource);
        resource
    }

    /// Declare a color output with explicit sizing.
    pub fn write_color_sized(
        &mut self,
        name: &str,
        format: TextureFormat,
        sizing: ResourceSizing,
    ) -> VirtualResourceId {
        self.write_color_impl(name, format, sizing)
    }

    /// Declare a color output with the input texture's width and height.
    pub fn write_color_matching(&mut self, name: &str, format: TextureFormat, reference: &str) -> VirtualResourceId {
        self.write_color_scaled_matching(name, format, reference, 1.0)
    }

    /// Declare a color output scaled from the input texture's dimensions.
    pub fn write_color_scaled_matching(
        &mut self,
        name: &str,
        format: TextureFormat,
        reference: &str,
        scale: f32,
    ) -> VirtualResourceId {
        let resource = self.lookup_resource(reference);
        assert!(
            matches!(
                self.graph.resources[resource.0 as usize].desc,
                VirtualResourceDesc::Texture { .. }
                    | VirtualResourceDesc::ImportedTexture { .. }
                    | VirtualResourceDesc::PendingRuntimeRenderTexture { .. }
            ),
            "matching color sizing requires a texture"
        );
        self.write_color_sized(name, format, ResourceSizing::Matching { resource, scale })
    }

    /// Declare a depth attachment output at viewport resolution.
    pub fn write_depth(&mut self, name: &str, format: TextureFormat) -> VirtualResourceId {
        let res_id = self.get_or_create_texture(
            name,
            format,
            ResourceSizing::ViewportRelative(1.0),
            TextureDimension::D2,
            1,
        );
        self.graph.passes[self.pass_id.0 as usize].depth_output = Some(res_id);
        res_id
    }

    /// Declare a depth attachment output matching `reference`'s width and height.
    pub fn write_depth_matching(&mut self, name: &str, format: TextureFormat, reference: &str) -> VirtualResourceId {
        let resource = self.lookup_resource(reference);
        assert!(
            matches!(
                self.graph.resources[resource.0 as usize].desc,
                VirtualResourceDesc::Texture { .. }
                    | VirtualResourceDesc::ImportedTexture { .. }
                    | VirtualResourceDesc::PendingRuntimeRenderTexture { .. }
            ),
            "matching depth sizing requires a texture"
        );
        let res_id = self.get_or_create_texture(
            name,
            format,
            ResourceSizing::Matching { resource, scale: 1.0 },
            TextureDimension::D2,
            1,
        );
        self.graph.passes[self.pass_id.0 as usize].depth_output = Some(res_id);
        res_id
    }

    /// Declare a depth attachment output with fixed dimensions from a region extent.
    /// Used for shadow atlas sub-regions where the texture dimensions are known
    /// at pass declaration time.
    pub fn write_depth_region(&mut self, name: &str, format: TextureFormat, region: Extent3d) -> VirtualResourceId {
        let res_id = self.get_or_create_texture(
            name,
            format,
            ResourceSizing::Fixed {
                width: region.width,
                height: region.height,
            },
            TextureDimension::D2,
            1,
        );
        let pass = &mut self.graph.passes[self.pass_id.0 as usize];
        pass.depth_output = Some(res_id);
        pass.depth_region = Some(region);
        res_id
    }

    /// Clear this pass's depth attachment independently of the camera policy.
    /// An explicit or implicit depth read still retains the earlier contents.
    pub fn clear_depth_attachment(&mut self) {
        self.clear_depth_attachment_to(1.0);
    }

    /// Clear this pass's depth attachment to `depth` independently of the camera policy.
    pub fn clear_depth_attachment_to(&mut self, depth: f32) {
        let pass = &mut self.graph.passes[self.pass_id.0 as usize];
        pass.clear_depth = true;
        pass.depth_clear_value = depth;
    }

    /// Read an existing depth buffer for depth testing without becoming a writer.
    ///
    /// Sets the depth attachment on the render pass (so the GPU performs depth
    /// testing) but only registers the pass as a *reader* of the resource.
    /// At execution time the depth attachment uses `LoadOp::Load` to preserve
    /// the contents written by an earlier pass.
    pub fn read_depth(&mut self, name: &str) -> VirtualResourceId {
        let res_id = self.lookup_resource(name);
        self.graph.resources[res_id.0 as usize].readers.push(self.pass_id);
        self.graph.passes[self.pass_id.0 as usize].reads.push(res_id);
        self.graph.passes[self.pass_id.0 as usize].depth_output = Some(res_id);
        res_id
    }

    /// Fallible variant of `read_depth`.
    pub fn try_read_depth(&mut self, name: &str) -> Result<VirtualResourceId, RenderGraphError> {
        let res_id = self.try_lookup_resource(name)?;
        self.graph.resources[res_id.0 as usize].readers.push(self.pass_id);
        self.graph.passes[self.pass_id.0 as usize].reads.push(res_id);
        self.graph.passes[self.pass_id.0 as usize].depth_output = Some(res_id);
        Ok(res_id)
    }

    /// Check whether a named resource already exists in the graph.
    pub fn has_resource(&self, name: &str) -> bool {
        self.graph.resource_names.contains_key(name)
    }

    /// Read a previously written texture resource, which the pass samples.
    pub fn read(&mut self, name: &str) -> VirtualResourceId {
        let res_id = self.lookup_resource(name);
        self.sample(res_id);
        res_id
    }

    /// Sample an existing multisampled attachment instead of its resolve.
    /// The attachment stays sampleable and resident through this pass.
    pub fn read_multisampled(&mut self, name: &str) -> VirtualResourceId {
        assert!(self.graph.sample_count() > 1, "multisampled reads need multisampling");
        let resource = self.lookup_resource(name);
        self.sample_attachment(resource);
        resource
    }

    /// Fallible variant of `read`.
    pub fn try_read(&mut self, name: &str) -> Result<VirtualResourceId, RenderGraphError> {
        let res_id = self.try_lookup_resource(name)?;
        self.sample(res_id);
        Ok(res_id)
    }

    fn sample(&mut self, res_id: VirtualResourceId) {
        self.graph.resources[res_id.0 as usize].readers.push(self.pass_id);
        let pass = &mut self.graph.passes[self.pass_id.0 as usize];
        pass.reads.push(res_id);
        pass.sampled.push(res_id);
        if let Some(inputs) = self.graph.resources[res_id.0 as usize].packed_color {
            self.sample_attachment(inputs.depth);
            if let Some(normal) = inputs.normal {
                self.sample_attachment(normal);
            }
        }
        if let Some(inputs) = self.graph.resources[res_id.0 as usize].packed_alpha {
            self.sample_attachment(inputs.model);
            self.sample_attachment(inputs.depth);
        }
    }

    // Raw attachment dependencies also survive building at1x and selecting MSAA later.
    fn sample_attachment(&mut self, resource: VirtualResourceId) {
        let readers = &mut self.graph.resources[resource.0 as usize].readers;
        if !readers.contains(&self.pass_id) {
            readers.push(self.pass_id);
        }
        let pass = &mut self.graph.passes[self.pass_id.0 as usize];
        if !pass.reads.contains(&resource) {
            pass.reads.push(resource);
        }
        if !pass.sampled_multisampled.contains(&resource) {
            pass.sampled_multisampled.push(resource);
        }
    }

    /// Read a previously written buffer resource.
    pub fn read_buffer(&mut self, name: &str) -> VirtualResourceId {
        let res_id = self.lookup_resource(name);
        self.graph.resources[res_id.0 as usize].readers.push(self.pass_id);
        self.graph.passes[self.pass_id.0 as usize].buffer_reads.push(res_id);
        res_id
    }

    /// Fallible variant of `read_buffer`.
    pub fn try_read_buffer(&mut self, name: &str) -> Result<VirtualResourceId, RenderGraphError> {
        let res_id = self.try_lookup_resource(name)?;
        self.graph.resources[res_id.0 as usize].readers.push(self.pass_id);
        self.graph.passes[self.pass_id.0 as usize].buffer_reads.push(res_id);
        Ok(res_id)
    }

    /// Write a storage buffer resource.
    pub fn write_buffer(&mut self, name: &str, usage: BufferUsages, size: u64) -> VirtualResourceId {
        self.try_write_buffer(name, usage, size)
            .unwrap_or_else(|_| panic!("duplicate resource name: \"{name}\""))
    }

    /// Fallible variant of `write_buffer`.
    pub fn try_write_buffer(
        &mut self,
        name: &str,
        usage: BufferUsages,
        size: u64,
    ) -> Result<VirtualResourceId, RenderGraphError> {
        let res_id = self.try_create_resource(name, VirtualResourceDesc::Buffer { usage, size })?;
        self.graph.resources[res_id.0 as usize].writer = Some(self.pass_id);
        self.graph.resources[res_id.0 as usize].writers.push(self.pass_id);
        self.graph.passes[self.pass_id.0 as usize].buffer_writes.push(res_id);
        Ok(res_id)
    }

    /// Configure stencil operations on the depth-stencil attachment.
    ///
    /// Must be called after `write_depth` / `write_depth_region` on this pass.
    pub fn set_stencil(&mut self, config: StencilPassConfig) {
        debug_assert!(
            self.graph.passes[self.pass_id.0 as usize].depth_output.is_some(),
            "set_stencil requires a depth output; call write_depth first"
        );
        self.graph.passes[self.pass_id.0 as usize].stencil_config = Some(config);
    }

    /// Enable multiview rendering for this pass over the first `layer_count`
    /// contiguous array layers (`base_layer = 0`).
    ///
    /// The pass's depth attachment must be a `D2Array` view spanning exactly
    /// `layer_count` layers (e.g. the default view of a texture created via
    /// `write_depth_array(.., layer_count)`), and the pipeline used to draw must
    /// be built with `multiview_mask = NonZeroU32::new((1 << layer_count) - 1)`.
    ///
    /// Equivalent to `set_multiview_window(0, layer_count)`.
    pub fn set_multiview(&mut self, layer_count: u32) {
        self.set_multiview_window(0, layer_count);
    }

    /// Enable multiview rendering for this pass over the contiguous layer window
    /// `[base_layer, base_layer + view_count)` of its depth array attachment.
    ///
    /// The executor binds the depth attachment as an explicit `D2Array` view with
    /// `base_array_layer = base_layer` and `array_layer_count = view_count`, and
    /// sets `multiview_mask = (1 << view_count) - 1`. `@builtin(view_index)` is
    /// 0-based within the pass, so the physical layer written is
    /// `base_layer + view_index`. The pipeline must be built with the same mask.
    ///
    /// `view_count` must not exceed the device's `max_multiview_view_count`
    /// (asserted in the executor where the cap is known).
    pub fn set_multiview_window(&mut self, base_layer: u32, view_count: u32) {
        self.graph.passes[self.pass_id.0 as usize].multiview = Some(MultiviewConfig {
            base_layer,
            layer_count: view_count,
        });
    }

    /// Write to an existing resource (e.g., an imported swapchain texture).
    ///
    /// Unlike `write_color`, this does not create a new resource. The resource
    /// must already exist (typically via `import_texture`). If the resource
    /// already has a writer, this pass depends on that writer for ordering.
    pub fn write_to(&mut self, name: &str) -> VirtualResourceId {
        let res_id = self.lookup_resource(name);
        self.write_to_resource(res_id);
        res_id
    }

    /// Fallible variant of `write_to`.
    pub fn try_write_to(&mut self, name: &str) -> Result<VirtualResourceId, RenderGraphError> {
        let res_id = self.try_lookup_resource(name)?;
        self.write_to_resource(res_id);
        Ok(res_id)
    }

    /// Write to an existing resource and clear it instead of loading the previous
    /// writer's contents.
    ///
    /// This still joins the resource's writer chain, so execution order remains
    /// deterministic, but it intentionally does not register an implicit read.
    pub fn write_to_cleared(&mut self, name: &str) -> VirtualResourceId {
        let res_id = self.lookup_resource(name);
        self.write_to_resource_without_read(res_id);
        res_id
    }

    /// Fallible variant of `write_to_cleared`.
    pub fn try_write_to_cleared(&mut self, name: &str) -> Result<VirtualResourceId, RenderGraphError> {
        let res_id = self.try_lookup_resource(name)?;
        self.write_to_resource_without_read(res_id);
        Ok(res_id)
    }

    pub(crate) fn read_existing_texture(&mut self, res_id: VirtualResourceId) {
        if !self.graph.passes[self.pass_id.0 as usize].sampled.contains(&res_id) {
            self.sample(res_id);
        }
    }

    pub(crate) fn write_existing_color(&mut self, res_id: VirtualResourceId, clear: Option<Color>) {
        if !self.graph.passes[self.pass_id.0 as usize]
            .color_outputs
            .contains(&res_id)
        {
            if clear.is_some() {
                self.write_to_resource_without_read(res_id);
            } else {
                self.write_to_resource(res_id);
            }
        }
        if let Some(color) = clear {
            let pass = &mut self.graph.passes[self.pass_id.0 as usize];
            pass.reads.retain(|id| *id != res_id);
            if let Some((_, existing)) = pass.color_clears.iter_mut().find(|(id, _)| *id == res_id) {
                *existing = color;
            } else {
                pass.color_clears.push((res_id, color));
            }
        }
    }

    pub(crate) fn write_existing_compute_texture(&mut self, res_id: VirtualResourceId) {
        if !self.graph.passes[self.pass_id.0 as usize]
            .color_outputs
            .contains(&res_id)
        {
            self.write_to_resource_without_read(res_id);
        }
    }

    pub(crate) fn read_existing_depth(&mut self, res_id: VirtualResourceId) {
        let readers = &mut self.graph.resources[res_id.0 as usize].readers;
        if !readers.contains(&self.pass_id) {
            readers.push(self.pass_id);
        }
        let pass = &mut self.graph.passes[self.pass_id.0 as usize];
        if !pass.reads.contains(&res_id) {
            pass.reads.push(res_id);
        }
        pass.depth_output = Some(res_id);
    }

    pub(crate) fn write_existing_depth(&mut self, res_id: VirtualResourceId, clear: Option<f32>) {
        let has_prior_writer = self.graph.resources[res_id.0 as usize].writer.is_some();
        let resource = &mut self.graph.resources[res_id.0 as usize];
        resource.writer = Some(self.pass_id);
        if !resource.writers.contains(&self.pass_id) {
            resource.writers.push(self.pass_id);
        }
        let pass = &mut self.graph.passes[self.pass_id.0 as usize];
        pass.depth_output = Some(res_id);
        if let Some(depth) = clear {
            pass.reads.retain(|id| *id != res_id);
            pass.clear_depth = true;
            pass.depth_clear_value = depth;
        } else if has_prior_writer && !pass.reads.contains(&res_id) {
            pass.reads.push(res_id);
        }
    }

    pub(crate) fn read_existing_buffer(&mut self, res_id: VirtualResourceId) {
        let readers = &mut self.graph.resources[res_id.0 as usize].readers;
        if !readers.contains(&self.pass_id) {
            readers.push(self.pass_id);
        }
        let pass = &mut self.graph.passes[self.pass_id.0 as usize];
        if !pass.buffer_reads.contains(&res_id) {
            pass.buffer_reads.push(res_id);
        }
    }

    pub(crate) fn write_existing_buffer(&mut self, res_id: VirtualResourceId) {
        let resource = &mut self.graph.resources[res_id.0 as usize];
        resource.writer = Some(self.pass_id);
        if !resource.writers.contains(&self.pass_id) {
            resource.writers.push(self.pass_id);
        }
        let pass = &mut self.graph.passes[self.pass_id.0 as usize];
        if !pass.buffer_writes.contains(&res_id) {
            pass.buffer_writes.push(res_id);
        }
    }

    fn write_to_resource(&mut self, res_id: VirtualResourceId) {
        // If there's a previous writer, add implicit read for ordering
        if self.graph.resources[res_id.0 as usize].writer.is_some() {
            self.graph.passes[self.pass_id.0 as usize].reads.push(res_id);
        }
        self.graph.resources[res_id.0 as usize].writer = Some(self.pass_id);
        self.graph.resources[res_id.0 as usize].writers.push(self.pass_id);
        self.graph.passes[self.pass_id.0 as usize].color_outputs.push(res_id);
    }

    fn write_to_resource_without_read(&mut self, res_id: VirtualResourceId) {
        self.graph.resources[res_id.0 as usize].writer = Some(self.pass_id);
        self.graph.resources[res_id.0 as usize].writers.push(self.pass_id);
        self.graph.passes[self.pass_id.0 as usize].color_outputs.push(res_id);
    }

    /// Set the execute callback for a render pass.
    pub fn set_execute(&mut self, f: impl FnOnce(&mut RenderPassContext, &RenderResources) + Send + Sync + 'static) {
        debug_assert_eq!(
            self.graph.passes[self.pass_id.0 as usize].kind,
            PassKind::Render,
            "set_execute is for render passes; use set_compute_execute for compute passes"
        );
        self.graph.render_callbacks.insert(self.pass_id, Box::new(f));
    }

    /// Set the execute callback for a render pass with ECS world access.
    ///
    /// The callback receives both the render pass context and a shared reference
    /// to the ECS `World`, enabling visibility queries, culling, and draw call
    /// generation from entity data.
    pub fn set_execute_with_world(
        &mut self,
        f: impl FnOnce(&mut RenderPassContext, &World, &RenderResources) + Send + Sync + 'static,
    ) {
        debug_assert_eq!(
            self.graph.passes[self.pass_id.0 as usize].kind,
            PassKind::Render,
            "set_execute_with_world is for render passes; use set_compute_execute_with_world for compute passes"
        );
        self.graph.render_world_callbacks.insert(self.pass_id, Box::new(f));
    }

    /// Set the execute callback for a compute pass.
    pub fn set_compute_execute(
        &mut self,
        f: impl FnOnce(&mut ComputePassContext, &RenderResources) + Send + Sync + 'static,
    ) {
        debug_assert_eq!(
            self.graph.passes[self.pass_id.0 as usize].kind,
            PassKind::Compute,
            "set_compute_execute is for compute passes; use set_execute for render passes"
        );
        self.graph.compute_callbacks.insert(self.pass_id, Box::new(f));
    }

    /// Set the execute callback for a compute pass with ECS world access.
    ///
    /// The callback receives both the compute pass context and a shared reference
    /// to the ECS `World`, enabling compute dispatches driven by entity data.
    pub fn set_compute_execute_with_world(
        &mut self,
        f: impl FnOnce(&mut ComputePassContext, &World, &RenderResources) + Send + Sync + 'static,
    ) {
        debug_assert_eq!(
            self.graph.passes[self.pass_id.0 as usize].kind,
            PassKind::Compute,
            "set_compute_execute_with_world is for compute passes; use set_execute_with_world for render passes"
        );
        self.graph.compute_world_callbacks.insert(self.pass_id, Box::new(f));
    }

    /// Keep this pass though no later pass reads what it writes, as when
    /// its result leaves the graph: a buffer it copies for the CPU to read
    /// back, or a texture it draws into for later frames. The passes it
    /// reads from are kept with it.
    pub fn keep(&mut self) {
        self.graph.passes[self.pass_id.0 as usize].kept = true;
    }

    // -- internal helpers --

    fn write_color_impl(&mut self, name: &str, format: TextureFormat, sizing: ResourceSizing) -> VirtualResourceId {
        let res_id = self.get_or_create_texture(name, format, sizing, TextureDimension::D2, 1);
        self.graph.passes[self.pass_id.0 as usize].color_outputs.push(res_id);
        res_id
    }

    /// Get existing texture resource or create a new one. If the resource already
    /// exists and has a writer, this pass gets an implicit read dependency for ordering.
    fn get_or_create_texture(
        &mut self,
        name: &str,
        format: TextureFormat,
        sizing: ResourceSizing,
        dimension: TextureDimension,
        depth_or_array_layers: u32,
    ) -> VirtualResourceId {
        let written = self
            .graph
            .resource_names
            .get(name)
            .is_some_and(|id| self.graph.resources[id.0 as usize].writer.is_some());
        let res_id = self.claim_texture(name, format, sizing, dimension, depth_or_array_layers);
        if written {
            self.graph.passes[self.pass_id.0 as usize].reads.push(res_id);
        }
        res_id
    }

    /// Get existing texture resource or create a new one, and make this pass its
    /// latest writer. The writer chain orders it after the earlier writers.
    fn claim_texture(
        &mut self,
        name: &str,
        format: TextureFormat,
        sizing: ResourceSizing,
        dimension: TextureDimension,
        depth_or_array_layers: u32,
    ) -> VirtualResourceId {
        let res_id = match self.graph.resource_names.get(name) {
            Some(&res_id) => {
                if let VirtualResourceDesc::Texture {
                    dimension: existing, ..
                } = &self.graph.resources[res_id.0 as usize].desc
                {
                    assert_eq!(
                        *existing, dimension,
                        "a graph texture keeps its dimensionality across writers"
                    );
                }
                res_id
            }
            None => self.create_resource(
                name,
                VirtualResourceDesc::Texture {
                    format,
                    sizing,
                    dimension,
                    depth_or_array_layers,
                    mip_levels: 1,
                    sample_count: None,
                    default_clear_color: None,
                },
            ),
        };
        self.graph.resources[res_id.0 as usize].writer = Some(self.pass_id);
        self.graph.resources[res_id.0 as usize].writers.push(self.pass_id);
        res_id
    }

    fn create_resource(&mut self, name: &str, desc: VirtualResourceDesc) -> VirtualResourceId {
        self.try_create_resource(name, desc)
            .unwrap_or_else(|_| panic!("duplicate resource name: \"{name}\""))
    }

    fn try_create_resource(
        &mut self,
        name: &str,
        desc: VirtualResourceDesc,
    ) -> Result<VirtualResourceId, RenderGraphError> {
        if self.graph.resource_names.contains_key(name) {
            return Err(RenderGraphError::DuplicateResource(name.to_string()));
        }
        let id = VirtualResourceId(self.graph.resources.len() as u32);
        self.graph.resources.push(crate::resource::VirtualResource {
            name: name.to_string(),
            desc,
            writer: None,
            writers: Vec::new(),
            readers: Vec::new(),
            packed_alpha: None,
            packed_color: None,
        });
        self.graph.resource_names.insert(name.to_string(), id);
        Ok(id)
    }

    fn lookup_resource(&self, name: &str) -> VirtualResourceId {
        self.try_lookup_resource(name)
            .unwrap_or_else(|_| panic!("resource \"{name}\" not found in graph"))
    }

    fn try_lookup_resource(&self, name: &str) -> Result<VirtualResourceId, RenderGraphError> {
        self.graph
            .resource_names
            .get(name)
            .copied()
            .ok_or_else(|| RenderGraphError::ResourceNotFound(name.to_string()))
    }
}

#[cfg(test)]
#[path = "tests/builder/mod.rs"]
mod tests;
