use std::collections::HashMap;
use std::sync::Arc;

use acacia_ecs::{Resource, World};
#[cfg(test)]
use acacia_gpu::{BufferUsages, TextureFormat};
use acacia_gpu::{Color, TextureHandle};

use crate::builder::PassBuilder;
use crate::compile::CompiledGraph;
use crate::context::{ComputePassContext, RenderPassContext, RenderResources};
use crate::error::RenderGraphError;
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
}

pub(crate) struct CompiledGraphCache {
    pub(crate) signature: u64,
    pub(crate) compiled: Arc<CompiledGraph>,
}

/// A frame render graph: an explicit DAG of render and compute passes with
/// declared inputs/outputs, rebuilt each frame.
pub struct RenderGraph {
    pub(crate) passes: Vec<PassDescriptor>,
    pub(crate) resources: Vec<VirtualResource>,
    pub(crate) resource_names: HashMap<String, VirtualResourceId>,
    pub(crate) output: Option<VirtualResourceId>,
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
    pub(crate) color_clear: Option<Color>,
    pub(crate) clear_depth: bool,
    pub(crate) compiled_cache: Option<CompiledGraphCache>,
}

impl Resource for RenderGraph {}

impl RenderGraph {
    pub fn new(viewport_width: u32, viewport_height: u32) -> Self {
        Self {
            passes: Vec::new(),
            resources: Vec::new(),
            resource_names: HashMap::new(),
            output: None,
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
            color_clear: Some(Color::BLACK),
            clear_depth: true,
            compiled_cache: None,
        }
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
        self.resources.clear();
        self.resource_names.clear();
        self.output = None;
        self.render_callbacks.clear();
        self.compute_callbacks.clear();
        self.render_world_callbacks.clear();
        self.compute_world_callbacks.clear();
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

    /// Update the clear color used for render pass color attachments.
    pub fn set_clear_color(&mut self, color: Color) {
        self.color_clear = Some(color);
    }

    /// Preserve existing color attachment contents instead of clearing.
    pub fn set_color_load(&mut self) {
        self.color_clear = None;
    }

    /// Current color attachment clear color. `None` means load.
    pub fn color_clear(&self) -> Option<Color> {
        self.color_clear
    }

    /// Configure whether depth attachments clear when first written.
    pub fn set_depth_clear(&mut self, clear: bool) {
        self.clear_depth = clear;
    }

    /// Whether depth attachments clear when first written.
    pub fn clear_depth(&self) -> bool {
        self.clear_depth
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
mod tests {
    use super::*;

    #[test]
    fn new_graph_is_empty() {
        let graph = RenderGraph::new(1920, 1080);
        assert_eq!(graph.pass_count(), 0);
        assert_eq!(graph.resource_count(), 0);
        assert!(graph.output.is_none());
        assert_eq!(graph.sample_count(), 1);
    }

    #[test]
    fn sample_count_accepts_supported_values() {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.set_sample_count(4);
        assert_eq!(graph.sample_count(), 4);
    }

    #[test]
    #[should_panic(expected = "sample_count must be one of 1, 2, 4, or 8")]
    fn sample_count_rejects_unsupported_values() {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.set_sample_count(3);
    }

    #[test]
    fn add_pass_increments_count() {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.add_pass("test", |_| {});
        assert_eq!(graph.pass_count(), 1);
    }

    #[test]
    fn try_add_pass_returns_error_and_rolls_back_existing_resource_edges() {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);

        let err = graph
            .try_add_pass("bad", |builder| {
                builder.try_write_to("swapchain")?;
                builder.try_read("missing")
            })
            .expect_err("setup error should be returned");

        assert!(matches!(err, RenderGraphError::ResourceNotFound(name) if name == "missing"));
        assert_eq!(graph.pass_count(), 0);
        assert_eq!(graph.resource_count(), 1);
        assert_eq!(graph.resources[0].writer, None);
        assert!(graph.resources[0].writers.is_empty());
        assert!(graph.resources[0].readers.is_empty());
    }

    #[test]
    fn add_compute_pass_increments_count() {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.add_compute_pass("test", |_| {});
        assert_eq!(graph.pass_count(), 1);
        assert_eq!(graph.passes[0].kind, PassKind::Compute);
    }

    #[test]
    fn try_add_compute_pass_returns_error_and_rolls_back_new_resources() {
        let mut graph = RenderGraph::new(1920, 1080);

        let err = graph
            .try_add_compute_pass("bad", |builder| {
                builder.try_write_buffer("data", BufferUsages::STORAGE, 1024)?;
                builder.try_write_buffer("data", BufferUsages::STORAGE, 2048)
            })
            .expect_err("duplicate resource should fail setup");

        assert!(matches!(err, RenderGraphError::DuplicateResource(name) if name == "data"));
        assert_eq!(graph.pass_count(), 0);
        assert_eq!(graph.resource_count(), 0);
        assert!(!graph.has_resource("data"));
    }

    #[test]
    fn import_texture_creates_resource() {
        let mut graph = RenderGraph::new(1920, 1080);
        let id = graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        assert_eq!(graph.resource_count(), 1);
        assert_eq!(id, VirtualResourceId(0));
    }

    #[test]
    fn set_output_stores_resource() {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        graph.set_output("swapchain");
        assert_eq!(graph.output, Some(VirtualResourceId(0)));
    }

    #[test]
    fn try_set_output_reports_missing_resource() {
        let mut graph = RenderGraph::new(1920, 1080);
        let err = graph
            .try_set_output("missing")
            .expect_err("missing output should be an error");
        assert!(matches!(err, RenderGraphError::ResourceNotFound(name) if name == "missing"));
    }

    #[test]
    fn clear_resets_state() {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.add_pass("test", |builder| {
            builder.write_color("color", TextureFormat::Rgba8Unorm);
        });
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
        graph.set_output("swap");
        graph.clear();
        assert_eq!(graph.pass_count(), 0);
        assert_eq!(graph.resource_count(), 0);
        assert!(graph.output.is_none());
    }

    #[test]
    fn set_viewport_updates_dimensions() {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.set_viewport(3840, 2160);
        assert_eq!(graph.viewport_x, 0);
        assert_eq!(graph.viewport_y, 0);
        assert_eq!(graph.viewport_width, 3840);
        assert_eq!(graph.viewport_height, 2160);
    }

    #[test]
    fn set_viewport_rect_updates_origin_and_dimensions() {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.set_viewport_rect(120, 80, 640, 360);
        assert_eq!(graph.viewport_rect(), (120, 80, 640, 360));
    }

    #[test]
    fn set_clear_color_updates_color_load_policy() {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.set_clear_color(Color {
            r: 0.2,
            g: 0.3,
            b: 0.4,
            a: 1.0,
        });
        assert_eq!(
            graph.color_clear(),
            Some(Color {
                r: 0.2,
                g: 0.3,
                b: 0.4,
                a: 1.0,
            })
        );
        graph.set_color_load();
        assert_eq!(graph.color_clear(), None);
    }

    #[test]
    fn set_depth_clear_updates_depth_policy() {
        let mut graph = RenderGraph::new(1920, 1080);
        assert!(graph.clear_depth());
        graph.set_depth_clear(false);
        assert!(!graph.clear_depth());
    }

    #[test]
    fn two_pass_read_write_chain() {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.add_pass("gbuffer", |builder| {
            builder.write_color("albedo", TextureFormat::Rgba8Unorm);
            builder.write_depth("depth", TextureFormat::Depth32Float);
        });
        graph.add_pass("lighting", |builder| {
            builder.read("albedo");
            builder.read("depth");
            builder.write_color("hdr", TextureFormat::Rgba16Float);
        });
        assert_eq!(graph.pass_count(), 2);
        assert_eq!(graph.resource_count(), 3); // albedo, depth, hdr
    }

    #[test]
    #[should_panic(expected = "duplicate resource name")]
    fn import_duplicate_name_panics() {
        let mut graph = RenderGraph::new(1920, 1080);
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
    }

    #[test]
    fn try_import_duplicate_name_returns_error() {
        let mut graph = RenderGraph::new(1920, 1080);
        graph
            .try_import_texture("swap", TextureHandle::PLACEHOLDER)
            .expect("first import should succeed");
        let err = graph
            .try_import_texture("swap", TextureHandle::PLACEHOLDER)
            .expect_err("duplicate import should be an error");
        assert!(matches!(err, RenderGraphError::DuplicateResource(name) if name == "swap"));
    }

    #[test]
    fn full_spec_graph_construction() {
        let mut graph = RenderGraph::new(1920, 1080);

        let _shadow_atlas = graph.import_texture("shadow_atlas", TextureHandle::PLACEHOLDER);

        graph.add_pass("shadow_csm_0", |builder| {
            builder.write_depth("shadow_depth", TextureFormat::Depth32Float);
        });

        graph.add_pass("gbuffer", |builder| {
            builder.write_color("albedo", TextureFormat::Rgba8Unorm);
            builder.write_color("normal", TextureFormat::Rgba16Float);
            builder.write_depth("depth", TextureFormat::Depth32Float);
        });

        graph.add_compute_pass("light_cluster", |builder| {
            builder.read("depth");
            builder.write_buffer("light_clusters", BufferUsages::STORAGE, 65536);
        });

        graph.add_pass("lighting", |builder| {
            builder.read("albedo");
            builder.read("normal");
            builder.read("depth");
            builder.read("shadow_atlas");
            builder.read_buffer("light_clusters");
            builder.write_color("hdr", TextureFormat::Rgba16Float);
        });

        graph.add_pass("bloom_downsample", |builder| {
            builder.read("hdr");
            builder.write_color_scaled("bloom_result", TextureFormat::Rgba16Float, 0.5);
        });

        graph.add_pass("tonemap", |builder| {
            builder.read("hdr");
            builder.read("bloom_result");
            builder.write_color("ldr", TextureFormat::Rgba8UnormSrgb);
        });

        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        graph.add_pass("composite", |builder| {
            builder.read("ldr");
            builder.write_to("swapchain");
        });

        graph.set_output("swapchain");

        assert_eq!(graph.pass_count(), 7);
        // shadow_atlas, shadow_depth, albedo, normal, depth, light_clusters,
        // hdr, bloom_result, ldr, swapchain = 10
        assert_eq!(graph.resource_count(), 10);
    }
}
