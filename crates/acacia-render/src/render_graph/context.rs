use acacia_app::RenderLayerMask;
use acacia_core::Matrix4x4;
use acacia_core::engine::ToScript;
use acacia_ecs::World;
use glam::Mat4;

use crate::camera::{CurrentRenderCamera, CurrentRenderCameraOutput, CurrentRenderView};
use crate::graph::RhiRenderGraph;
use crate::script_feature::{AcaciaRenderCamera, CurrentScriptRenderCamera};
use crate::view_history::CurrentViewHistory;

/// Engine-only descriptor for constructing a standalone [`RenderGraphContext`].
#[derive(Debug, Clone, Default)]
pub struct RenderGraphContextDesc {
    pub camera: Option<AcaciaRenderCamera>,
    pub frame_index: u64,
    pub history_valid: bool,
    pub previous_view_projection: Option<Mat4>,
    pub view_projection: Option<Mat4>,
    pub render_width: u32,
    pub render_height: u32,
    pub sample_count: u32,
}

/// Per-view or per-frame metadata passed alongside [`crate::RenderGraph`] during
/// pass construction.
pub struct RenderGraphContext<'w> {
    camera: Option<AcaciaRenderCamera>,
    frame_index: u64,
    history_valid: bool,
    previous_view_projection: Option<Mat4>,
    view_projection: Option<Mat4>,
    render_width: u32,
    render_height: u32,
    sample_count: u32,
    pub(crate) world: Option<&'w World>,
}

impl<'w> RenderGraphContext<'w> {
    pub(crate) fn for_output(graph: &RhiRenderGraph, world: &'w World) -> Self {
        let (_, _, render_width, render_height) = graph.viewport_rect();
        let camera = resolve_camera(graph, world);
        let (frame_index, history_valid, previous_view_projection) = world
            .get_resource::<CurrentViewHistory>()
            .map(|history| {
                (
                    history.frame_index(),
                    history.is_valid(),
                    history.previous_view_projection(),
                )
            })
            .unwrap_or((0, false, None));
        let view_projection = world
            .get_resource::<CurrentRenderView>()
            .map(|view| view.view_projection);
        Self {
            camera: Some(camera),
            frame_index,
            history_valid,
            previous_view_projection,
            view_projection,
            render_width,
            render_height,
            sample_count: graph.sample_count(),
            world: Some(world),
        }
    }

    pub(crate) fn for_frame(graph: &RhiRenderGraph, world: &'w World) -> Self {
        let (_, _, render_width, render_height) = graph.viewport_rect();
        Self {
            camera: None,
            frame_index: 0,
            history_valid: false,
            previous_view_projection: None,
            view_projection: None,
            render_width,
            render_height,
            sample_count: graph.sample_count(),
            world: Some(world),
        }
    }

    pub(crate) fn standalone(desc: RenderGraphContextDesc, world: Option<&'w World>) -> Self {
        Self {
            camera: desc.camera,
            frame_index: desc.frame_index,
            history_valid: desc.history_valid,
            previous_view_projection: desc.previous_view_projection,
            view_projection: desc.view_projection,
            render_width: desc.render_width,
            render_height: desc.render_height,
            sample_count: desc.sample_count,
            world,
        }
    }

    /// Active camera metadata for per-camera graphs, or `None` in frame-level passes.
    pub fn camera(&self) -> Option<&AcaciaRenderCamera> {
        self.camera.as_ref()
    }

    /// Consecutive frames rendered by this view with its current shape (`0` on first frame or after reset).
    pub fn frame_index(&self) -> u64 {
        self.frame_index
    }

    /// Whether previous-frame history textures and matrices are valid for this view.
    pub fn history_valid(&self) -> bool {
        self.history_valid
    }

    /// Previous frame's unjittered view-projection matrix, if available.
    pub fn previous_view_projection(&self) -> Option<Matrix4x4> {
        self.previous_view_projection.to_script()
    }

    /// Current frame's view-projection matrix, if available.
    pub fn view_projection(&self) -> Option<Matrix4x4> {
        self.view_projection.to_script()
    }

    /// Render target width in pixels (after render scale).
    pub fn render_width(&self) -> u32 {
        self.render_width
    }

    /// Render target height in pixels (after render scale).
    pub fn render_height(&self) -> u32 {
        self.render_height
    }

    /// Active MSAA sample count for the view.
    pub fn sample_count(&self) -> u32 {
        self.sample_count
    }

    pub(crate) fn to_desc(&self) -> RenderGraphContextDesc {
        RenderGraphContextDesc {
            camera: self.camera.clone(),
            frame_index: self.frame_index,
            history_valid: self.history_valid,
            previous_view_projection: self.previous_view_projection,
            view_projection: self.view_projection,
            render_width: self.render_width,
            render_height: self.render_height,
            sample_count: self.sample_count,
        }
    }
}

fn resolve_camera(graph: &RhiRenderGraph, world: &World) -> AcaciaRenderCamera {
    if let Some(current) = world.get_resource::<CurrentScriptRenderCamera>() {
        return current.0.clone();
    }
    let (_, _, width, height) = graph.viewport_rect();
    let mut camera = AcaciaRenderCamera::new(width, height);
    if let Some(current) = world.get_resource::<CurrentRenderCamera>() {
        camera = camera
            .with_entity(current.entity)
            .with_kind(current.kind)
            .with_is_main(current.is_main)
            .with_culling_mask(RenderLayerMask::new(current.culling_mask));
    }
    if let Some(output) = world.get_resource::<CurrentRenderCameraOutput>() {
        camera = camera
            .with_clear_mode(output.clear_mode)
            .with_is_capture(output.capture);
    }
    camera
}
