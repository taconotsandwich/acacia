//! The environment's GPU work, handed to the sky feature that schedules it.

use std::sync::Arc;

use acacia_ecs::{Resource, World};
use acacia_render::RenderGraph;

/// Adds the environment's passes to the graphs the sky feature builds.
///
/// The environment owns its GPU work: the atmosphere's lookup tables and,
/// later, its captures and clouds. The renderer feature that decides
/// whether a pipeline draws a sky does not depend on the environment, so
/// the environment puts its builder in the world as [`EnvironmentPasses`]
/// and the sky feature calls it while it builds its own graphs. The work
/// then runs in exactly the pipelines that draw a sky.
pub trait EnvironmentPassBuilder: Send + Sync + 'static {
    /// Add the passes the frame's outputs share to the frame graph. See
    /// [`RenderFeature::build_frame`](acacia_render::RenderFeature::build_frame).
    fn build_frame(&self, graph: &mut RenderGraph, world: &World);

    /// Add the passes of the view being rendered, which draws a sky, to its
    /// graph, before the sky feature's own. See
    /// [`RenderFeature::build`](acacia_render::RenderFeature::build).
    fn build_view(&self, graph: &mut RenderGraph, world: &World);
}

/// The environment's pass builder, present while an environment that draws
/// on the GPU is in the app.
#[derive(Clone)]
pub struct EnvironmentPasses(pub Arc<dyn EnvironmentPassBuilder>);

impl Resource for EnvironmentPasses {}
