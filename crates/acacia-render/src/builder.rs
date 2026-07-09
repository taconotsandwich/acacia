use acacia_ecs::World;

use crate::context::{ComputePassContext, RenderPassContext, RenderResources};
use crate::error::RenderGraphError;
use crate::graph::RenderGraph;
use crate::pass::{MultiviewConfig, PassId, PassKind, StencilPassConfig};
use crate::resource::{ResourceSizing, VirtualResourceDesc, VirtualResourceId};

/// Builder for declaring a pass's resource inputs and outputs.
///
/// Obtained from `RenderGraph::add_pass()` or `RenderGraph::add_compute_pass()`.
pub struct PassBuilder<'g> {
    pub(crate) graph: &'g mut RenderGraph,
    pub(crate) pass_id: PassId,
}

impl<'g> PassBuilder<'g> {
    /// Declare a color attachment output at viewport resolution.
    pub fn write_color(&mut self, name: &str, format: wgpu::TextureFormat) {
        self.write_color_impl(name, format, ResourceSizing::ViewportRelative(1.0));
    }

    /// Declare a color attachment output scaled relative to the viewport.
    pub fn write_color_scaled(&mut self, name: &str, format: wgpu::TextureFormat, scale: f32) {
        self.write_color_impl(name, format, ResourceSizing::ViewportRelative(scale));
    }

    /// Declare a color attachment output with fixed pixel dimensions.
    pub fn write_color_fixed(
        &mut self,
        name: &str,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) {
        self.write_color_impl(name, format, ResourceSizing::Fixed { width, height });
    }

    /// Declare a depth attachment output at viewport resolution.
    pub fn write_depth(&mut self, name: &str, format: wgpu::TextureFormat) {
        let res_id =
            self.get_or_create_texture(name, format, ResourceSizing::ViewportRelative(1.0), 1);
        self.graph.passes[self.pass_id.0 as usize].depth_output = Some(res_id);
    }

    /// Declare a square, multi-layer depth array attachment output.
    ///
    /// Creates an array texture of `layer_count` square layers, each
    /// `layer_resolution x layer_resolution`, and sets it as this pass's depth
    /// output. The physical texture is `D2` with `depth_or_array_layers =
    /// layer_count`; its default view is `D2Array`, which a multiview pass
    /// renders to across all layers at once. Pair with `set_multiview(layer_count)`.
    pub fn write_depth_array(
        &mut self,
        name: &str,
        format: wgpu::TextureFormat,
        layer_resolution: u32,
        layer_count: u32,
    ) {
        let res_id = self.get_or_create_texture(
            name,
            format,
            ResourceSizing::Fixed {
                width: layer_resolution,
                height: layer_resolution,
            },
            layer_count,
        );
        self.graph.passes[self.pass_id.0 as usize].depth_output = Some(res_id);
    }

    /// Declare a window into a (possibly shared) multi-layer depth array.
    ///
    /// Creates -- or reuses, if it already exists -- a square depth array of
    /// `total_layers` layers, each `layer_resolution x layer_resolution`, sets it
    /// as this pass's depth output, and configures the pass as a multiview pass
    /// over the contiguous window `[base_layer, base_layer + view_count)`.
    ///
    /// This is the windowed counterpart to `write_depth_array` + `set_multiview`:
    /// many passes can each target a disjoint window of one larger array, every
    /// pass staying within the adapter's `max_multiview_view_count`. The matching
    /// pipeline must be built with `multiview_mask = (1 << view_count) - 1`, and
    /// `@builtin(view_index)` (0-based within the pass) selects the layer, so the
    /// physical layer written is `base_layer + view_index`.
    ///
    /// `base_layer + view_count` must not exceed `total_layers`.
    pub fn write_depth_array_window(
        &mut self,
        name: &str,
        format: wgpu::TextureFormat,
        layer_resolution: u32,
        total_layers: u32,
        base_layer: u32,
        view_count: u32,
    ) {
        debug_assert!(
            base_layer + view_count <= total_layers,
            "multiview window [{base_layer}, {}) exceeds array layer count {total_layers}",
            base_layer + view_count
        );
        let res_id = self.get_or_create_texture(
            name,
            format,
            ResourceSizing::Fixed {
                width: layer_resolution,
                height: layer_resolution,
            },
            total_layers,
        );
        self.graph.passes[self.pass_id.0 as usize].depth_output = Some(res_id);
        self.set_multiview_window(base_layer, view_count);
    }

    /// Declare a depth attachment output with fixed dimensions from a region extent.
    /// Used for shadow atlas sub-regions where the texture dimensions are known
    /// at pass declaration time.
    pub fn write_depth_region(
        &mut self,
        name: &str,
        format: wgpu::TextureFormat,
        region: wgpu::Extent3d,
    ) {
        let res_id = self.get_or_create_texture(
            name,
            format,
            ResourceSizing::Fixed {
                width: region.width,
                height: region.height,
            },
            1,
        );
        let pass = &mut self.graph.passes[self.pass_id.0 as usize];
        pass.depth_output = Some(res_id);
        pass.depth_region = Some(region);
    }

    /// Read an existing depth buffer for depth testing without becoming a writer.
    ///
    /// Sets the depth attachment on the render pass (so the GPU performs depth
    /// testing) but only registers the pass as a *reader* of the resource.
    /// At execution time the depth attachment uses `LoadOp::Load` to preserve
    /// the contents written by an earlier pass.
    pub fn read_depth(&mut self, name: &str) {
        let res_id = self.lookup_resource(name);
        self.graph.resources[res_id.0 as usize]
            .readers
            .push(self.pass_id);
        self.graph.passes[self.pass_id.0 as usize]
            .reads
            .push(res_id);
        self.graph.passes[self.pass_id.0 as usize].depth_output = Some(res_id);
    }

    /// Fallible variant of `read_depth`.
    pub fn try_read_depth(&mut self, name: &str) -> Result<(), RenderGraphError> {
        let res_id = self.try_lookup_resource(name)?;
        self.graph.resources[res_id.0 as usize]
            .readers
            .push(self.pass_id);
        self.graph.passes[self.pass_id.0 as usize]
            .reads
            .push(res_id);
        self.graph.passes[self.pass_id.0 as usize].depth_output = Some(res_id);
        Ok(())
    }

    /// Check whether a named resource already exists in the graph.
    pub fn has_resource(&self, name: &str) -> bool {
        self.graph.resource_names.contains_key(name)
    }

    /// Read a previously written texture resource.
    pub fn read(&mut self, name: &str) {
        let res_id = self.lookup_resource(name);
        self.graph.resources[res_id.0 as usize]
            .readers
            .push(self.pass_id);
        self.graph.passes[self.pass_id.0 as usize]
            .reads
            .push(res_id);
    }

    /// Fallible variant of `read`.
    pub fn try_read(&mut self, name: &str) -> Result<(), RenderGraphError> {
        let res_id = self.try_lookup_resource(name)?;
        self.graph.resources[res_id.0 as usize]
            .readers
            .push(self.pass_id);
        self.graph.passes[self.pass_id.0 as usize]
            .reads
            .push(res_id);
        Ok(())
    }

    /// Read a previously written buffer resource.
    pub fn read_buffer(&mut self, name: &str) {
        let res_id = self.lookup_resource(name);
        self.graph.resources[res_id.0 as usize]
            .readers
            .push(self.pass_id);
        self.graph.passes[self.pass_id.0 as usize]
            .buffer_reads
            .push(res_id);
    }

    /// Fallible variant of `read_buffer`.
    pub fn try_read_buffer(&mut self, name: &str) -> Result<(), RenderGraphError> {
        let res_id = self.try_lookup_resource(name)?;
        self.graph.resources[res_id.0 as usize]
            .readers
            .push(self.pass_id);
        self.graph.passes[self.pass_id.0 as usize]
            .buffer_reads
            .push(res_id);
        Ok(())
    }

    /// Write a storage buffer resource.
    pub fn write_buffer(&mut self, name: &str, usage: wgpu::BufferUsages, size: u64) {
        self.try_write_buffer(name, usage, size)
            .unwrap_or_else(|_| panic!("duplicate resource name: \"{name}\""));
    }

    /// Fallible variant of `write_buffer`.
    pub fn try_write_buffer(
        &mut self,
        name: &str,
        usage: wgpu::BufferUsages,
        size: u64,
    ) -> Result<(), RenderGraphError> {
        let res_id = self.try_create_resource(name, VirtualResourceDesc::Buffer { usage, size })?;
        self.graph.resources[res_id.0 as usize].writer = Some(self.pass_id);
        self.graph.resources[res_id.0 as usize]
            .writers
            .push(self.pass_id);
        self.graph.passes[self.pass_id.0 as usize]
            .buffer_writes
            .push(res_id);
        Ok(())
    }

    /// Configure stencil operations on the depth-stencil attachment.
    ///
    /// Must be called after `write_depth` / `write_depth_region` on this pass.
    pub fn set_stencil(&mut self, config: StencilPassConfig) {
        debug_assert!(
            self.graph.passes[self.pass_id.0 as usize]
                .depth_output
                .is_some(),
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
    pub fn write_to(&mut self, name: &str) {
        let res_id = self.lookup_resource(name);
        self.write_to_resource(res_id);
    }

    /// Fallible variant of `write_to`.
    pub fn try_write_to(&mut self, name: &str) -> Result<(), RenderGraphError> {
        let res_id = self.try_lookup_resource(name)?;
        self.write_to_resource(res_id);
        Ok(())
    }

    /// Write to an existing resource and clear it instead of loading the previous
    /// writer's contents.
    ///
    /// This still joins the resource's writer chain, so execution order remains
    /// deterministic, but it intentionally does not register an implicit read.
    pub fn write_to_cleared(&mut self, name: &str) {
        let res_id = self.lookup_resource(name);
        self.write_to_resource_without_read(res_id);
    }

    /// Fallible variant of `write_to_cleared`.
    pub fn try_write_to_cleared(&mut self, name: &str) -> Result<(), RenderGraphError> {
        let res_id = self.try_lookup_resource(name)?;
        self.write_to_resource_without_read(res_id);
        Ok(())
    }

    fn write_to_resource(&mut self, res_id: VirtualResourceId) {
        // If there's a previous writer, add implicit read for ordering
        if self.graph.resources[res_id.0 as usize].writer.is_some() {
            self.graph.passes[self.pass_id.0 as usize]
                .reads
                .push(res_id);
        }
        self.graph.resources[res_id.0 as usize].writer = Some(self.pass_id);
        self.graph.resources[res_id.0 as usize]
            .writers
            .push(self.pass_id);
        self.graph.passes[self.pass_id.0 as usize]
            .color_outputs
            .push(res_id);
    }

    fn write_to_resource_without_read(&mut self, res_id: VirtualResourceId) {
        self.graph.resources[res_id.0 as usize].writer = Some(self.pass_id);
        self.graph.resources[res_id.0 as usize]
            .writers
            .push(self.pass_id);
        self.graph.passes[self.pass_id.0 as usize]
            .color_outputs
            .push(res_id);
    }

    /// Set the execute callback for a render pass.
    pub fn set_execute(
        &mut self,
        f: impl FnOnce(&mut RenderPassContext, &RenderResources) + Send + Sync + 'static,
    ) {
        debug_assert_eq!(
            self.graph.passes[self.pass_id.0 as usize].kind,
            PassKind::Render,
            "set_execute is for render passes; use set_compute_execute for compute passes"
        );
        self.graph
            .render_callbacks
            .insert(self.pass_id, Box::new(f));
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
        self.graph
            .render_world_callbacks
            .insert(self.pass_id, Box::new(f));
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
        self.graph
            .compute_callbacks
            .insert(self.pass_id, Box::new(f));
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
        self.graph
            .compute_world_callbacks
            .insert(self.pass_id, Box::new(f));
    }

    // -- internal helpers --

    fn write_color_impl(
        &mut self,
        name: &str,
        format: wgpu::TextureFormat,
        sizing: ResourceSizing,
    ) {
        let res_id = self.get_or_create_texture(name, format, sizing, 1);
        self.graph.passes[self.pass_id.0 as usize]
            .color_outputs
            .push(res_id);
    }

    /// Get existing texture resource or create a new one. If the resource already
    /// exists and has a writer, this pass gets an implicit read dependency for ordering.
    fn get_or_create_texture(
        &mut self,
        name: &str,
        format: wgpu::TextureFormat,
        sizing: ResourceSizing,
        array_layers: u32,
    ) -> VirtualResourceId {
        if let Some(&res_id) = self.graph.resource_names.get(name) {
            // Resource already exists; create ordering dependency on previous writer
            if self.graph.resources[res_id.0 as usize].writer.is_some() {
                self.graph.passes[self.pass_id.0 as usize]
                    .reads
                    .push(res_id);
            }
            self.graph.resources[res_id.0 as usize].writer = Some(self.pass_id);
            self.graph.resources[res_id.0 as usize]
                .writers
                .push(self.pass_id);
            res_id
        } else {
            let res_id = self.create_resource(
                name,
                VirtualResourceDesc::Texture {
                    format,
                    sizing,
                    array_layers,
                },
            );
            self.graph.resources[res_id.0 as usize].writer = Some(self.pass_id);
            self.graph.resources[res_id.0 as usize]
                .writers
                .push(self.pass_id);
            res_id
        }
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
mod tests {
    use super::*;

    fn test_graph() -> RenderGraph {
        RenderGraph::new(1920, 1080)
    }

    #[test]
    fn write_color_creates_resource() {
        let mut graph = test_graph();
        graph.add_pass("test", |builder| {
            builder.write_color("albedo", wgpu::TextureFormat::Rgba8Unorm);
        });
        assert_eq!(graph.resource_count(), 1);
    }

    #[test]
    fn write_depth_creates_resource() {
        let mut graph = test_graph();
        graph.add_pass("test", |builder| {
            builder.write_depth("depth", wgpu::TextureFormat::Depth32Float);
        });
        assert_eq!(graph.resource_count(), 1);
    }

    #[test]
    fn write_color_scaled_creates_resource() {
        let mut graph = test_graph();
        graph.add_pass("test", |builder| {
            builder.write_color_scaled("bloom", wgpu::TextureFormat::Rgba16Float, 0.5);
        });
        assert_eq!(graph.resource_count(), 1);
        match &graph.resources[0].desc {
            VirtualResourceDesc::Texture { sizing, .. } => {
                assert_eq!(*sizing, ResourceSizing::ViewportRelative(0.5));
            }
            _ => panic!("expected Texture"),
        }
    }

    #[test]
    fn write_color_fixed_creates_resource() {
        let mut graph = test_graph();
        graph.add_pass("test", |builder| {
            builder.write_color_fixed("shadow", wgpu::TextureFormat::Depth32Float, 2048, 2048);
        });
        match &graph.resources[0].desc {
            VirtualResourceDesc::Texture { sizing, .. } => {
                assert_eq!(
                    *sizing,
                    ResourceSizing::Fixed {
                        width: 2048,
                        height: 2048
                    }
                );
            }
            _ => panic!("expected Texture"),
        }
    }

    #[test]
    fn read_links_resource_to_pass() {
        let mut graph = test_graph();
        graph.add_pass("writer", |builder| {
            builder.write_color("color", wgpu::TextureFormat::Rgba8Unorm);
        });
        graph.add_pass("reader", |builder| {
            builder.read("color");
        });
        let readers = &graph.resources[0].readers;
        assert_eq!(readers.len(), 1);
        assert_eq!(readers[0], PassId(1));
    }

    #[test]
    fn try_read_reports_missing_resource() {
        let mut graph = test_graph();
        graph.add_pass("reader", |builder| {
            let err = builder
                .try_read("missing")
                .expect_err("missing resource should be an error");
            assert!(matches!(err, RenderGraphError::ResourceNotFound(name) if name == "missing"));
        });
    }

    #[test]
    fn write_buffer_creates_buffer_resource() {
        let mut graph = test_graph();
        graph.add_compute_pass("cluster", |builder| {
            builder.write_buffer("clusters", wgpu::BufferUsages::STORAGE, 4096);
        });
        assert_eq!(graph.resource_count(), 1);
        match &graph.resources[0].desc {
            VirtualResourceDesc::Buffer { usage, size } => {
                assert!(usage.contains(wgpu::BufferUsages::STORAGE));
                assert_eq!(*size, 4096);
            }
            _ => panic!("expected Buffer"),
        }
    }

    #[test]
    fn try_write_buffer_reports_duplicate_resource() {
        let mut graph = test_graph();
        graph.add_compute_pass("writer", |builder| {
            builder
                .try_write_buffer("data", wgpu::BufferUsages::STORAGE, 1024)
                .expect("first write should succeed");
            let err = builder
                .try_write_buffer("data", wgpu::BufferUsages::STORAGE, 1024)
                .expect_err("duplicate write should be an error");
            assert!(matches!(err, RenderGraphError::DuplicateResource(name) if name == "data"));
        });
    }

    #[test]
    fn read_buffer_links_resource() {
        let mut graph = test_graph();
        graph.add_compute_pass("writer", |builder| {
            builder.write_buffer("data", wgpu::BufferUsages::STORAGE, 1024);
        });
        graph.add_pass("reader", |builder| {
            builder.read_buffer("data");
        });
        let pass = &graph.passes[1];
        assert_eq!(pass.buffer_reads.len(), 1);
    }

    #[test]
    fn write_to_existing_resource() {
        let mut graph = test_graph();
        graph.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
        graph.add_pass("composite", |builder| {
            builder.write_to("swapchain");
        });
        assert_eq!(graph.resources[0].writer, Some(PassId(0)));
    }

    #[test]
    fn try_write_to_reports_missing_resource() {
        let mut graph = test_graph();
        graph.add_pass("composite", |builder| {
            let err = builder
                .try_write_to("swapchain")
                .expect_err("missing target should be an error");
            assert!(matches!(err, RenderGraphError::ResourceNotFound(name) if name == "swapchain"));
        });
    }

    #[test]
    fn write_color_to_existing_creates_ordering_dependency() {
        let mut graph = test_graph();
        graph.add_pass("tonemap", |builder| {
            builder.write_color("ldr", wgpu::TextureFormat::Rgba8UnormSrgb);
        });
        graph.add_pass("gizmos", |builder| {
            builder.write_color("ldr", wgpu::TextureFormat::Rgba8UnormSrgb);
        });
        // gizmos should have an implicit read on ldr for ordering
        let gizmos_reads = &graph.passes[1].reads;
        assert_eq!(gizmos_reads.len(), 1);
        // ldr's writer should now be gizmos
        assert_eq!(graph.resources[0].writer, Some(PassId(1)));
    }

    #[test]
    fn write_to_cleared_preserves_writer_chain_without_reading() {
        let mut graph = test_graph();
        graph.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
        graph.add_pass("composite", |builder| {
            builder.write_to("swapchain");
        });
        graph.add_pass("clear_overlay_base", |builder| {
            builder.write_to_cleared("swapchain");
        });

        assert_eq!(graph.resources[0].writers, vec![PassId(0), PassId(1)]);
        assert!(graph.passes[1].reads.is_empty());
        assert_eq!(graph.resources[0].writer, Some(PassId(1)));
    }

    #[test]
    fn set_execute_stores_render_callback() {
        let mut graph = test_graph();
        graph.add_pass("test", |builder| {
            builder.set_execute(|_ctx, _res| {});
        });
        assert!(graph.render_callbacks.contains_key(&PassId(0)));
    }

    #[test]
    fn set_compute_execute_stores_compute_callback() {
        let mut graph = test_graph();
        graph.add_compute_pass("test", |builder| {
            builder.set_compute_execute(|_ctx, _res| {});
        });
        assert!(graph.compute_callbacks.contains_key(&PassId(0)));
    }

    #[test]
    #[should_panic(expected = "duplicate resource name")]
    fn duplicate_buffer_name_panics() {
        let mut graph = test_graph();
        graph.add_compute_pass("a", |builder| {
            builder.write_buffer("data", wgpu::BufferUsages::STORAGE, 1024);
        });
        graph.add_compute_pass("b", |builder| {
            builder.write_buffer("data", wgpu::BufferUsages::STORAGE, 2048);
        });
    }

    #[test]
    #[should_panic(expected = "not found in graph")]
    fn read_nonexistent_resource_panics() {
        let mut graph = test_graph();
        graph.add_pass("test", |builder| {
            builder.read("does_not_exist");
        });
    }
}
