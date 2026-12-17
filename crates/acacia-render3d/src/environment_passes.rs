//! The environment's GPU work, handed to the sky feature that schedules it.

use std::sync::Arc;

use acacia_ecs::{Resource, World};
use acacia_render::RenderGraph;

/// The authored cloud quality, shared by the sky feature and its environment builder.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum CloudQuality {
    #[default]
    Reference,
    Low,
    Medium,
    High,
}

impl CloudQuality {
    /// The fraction of the scene-depth extent marched along each axis.
    #[doc(hidden)]
    pub fn resolution_scale(self) -> f32 {
        match self {
            Self::Reference => 1.0,
            Self::Low => 0.25,
            Self::Medium | Self::High => 0.5,
        }
    }
}

impl TryFrom<u32> for CloudQuality {
    type Error = &'static str;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Reference),
            1 => Ok(Self::Low),
            2 => Ok(Self::Medium),
            3 => Ok(Self::High),
            _ => Err("clouds_quality must be Reference, Low, Medium, or High"),
        }
    }
}

/// Error preparing shared per-frame environment GPU work.
#[derive(Debug)]
pub enum EnvironmentPrepareError {
    MissingResource(&'static str),
    Shader(acacia_shader::ShaderError),
    Gpu(acacia_gpu::GpuError),
}

impl std::fmt::Display for EnvironmentPrepareError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingResource(message) => f.write_str(message),
            Self::Shader(error) => error.fmt(f),
            Self::Gpu(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for EnvironmentPrepareError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::MissingResource(_) => None,
            Self::Shader(error) => Some(error),
            Self::Gpu(error) => Some(error),
        }
    }
}

impl From<acacia_shader::ShaderError> for EnvironmentPrepareError {
    fn from(error: acacia_shader::ShaderError) -> Self {
        Self::Shader(error)
    }
}

impl From<acacia_gpu::GpuError> for EnvironmentPrepareError {
    fn from(error: acacia_gpu::GpuError) -> Self {
        Self::Gpu(error)
    }
}

/// Adds the environment's passes to the graphs the sky feature builds.
///
/// The environment owns its GPU work: the atmosphere's lookup tables and,
/// later, its captures and clouds. The renderer feature that decides
/// whether a pipeline draws a sky does not depend on the environment, so
/// the environment puts its builder in the world as [`EnvironmentPasses`]
/// and the sky feature calls it while it builds its own graphs. The work
/// then runs in exactly the pipelines that draw a sky.
pub trait EnvironmentPassBuilder: Send + Sync + 'static {
    /// Prepare immutable shared work from the one admitted frame receiver plan.
    fn prepare_frame(&self, world: &mut World) -> Result<(), EnvironmentPrepareError>;

    /// Add the passes the frame's outputs share to the frame graph. See
    /// [`AcaciaRenderFeature::build_frame`](acacia_render::AcaciaRenderFeature::build_frame).
    /// `update` is when the pipeline drawing the sky wants the environment
    /// its scene is lit by captured again.
    fn build_frame(&self, graph: &mut RenderGraph, world: &World, update: SkyEnvironmentUpdate);

    /// Add the passes of the view being rendered, which draws a sky, to its
    /// graph, before the sky feature's own. See
    /// [`AcaciaRenderFeature::build`](acacia_render::AcaciaRenderFeature::build).
    fn build_view(&self, graph: &mut RenderGraph, world: &World);

    /// Build this view's finite-distance atmosphere radiance and RGB
    /// transmission volumes. The caller must consume or retain both outputs.
    fn build_aerial(&self, graph: &mut RenderGraph, world: &World, slices: u32) -> bool;

    /// Add the pass named `sky` that draws the sky of the view being
    /// rendered behind its scene, after [`Self::build_view`], when the
    /// environment draws that sky, and say whether it did. When it does not,
    /// the sky feature draws its cubemap sky.
    fn build_sky(&self, graph: &mut RenderGraph, world: &World) -> bool;

    /// March the available cloud layer for this view.
    fn build_clouds(&self, graph: &mut RenderGraph, world: &World, quality: CloudQuality);

    /// Compose the marched cloud transport after the view background.
    fn composite_clouds(&self, graph: &mut RenderGraph, world: &World);
}

/// When a pipeline that draws a sky captures the environment its scene is
/// lit by again.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum SkyEnvironmentUpdate {
    /// When the sky changes.
    #[default]
    OnChange,
    /// Every frame.
    EveryFrame,
}

impl TryFrom<u32> for SkyEnvironmentUpdate {
    type Error = &'static str;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::OnChange),
            1 => Ok(Self::EveryFrame),
            _ => Err("environment_update must be OnChange or EveryFrame"),
        }
    }
}

/// The environment's pass builder, present while an environment that draws
/// on the GPU is in the app.
#[derive(Clone)]
pub struct EnvironmentPasses(pub Arc<dyn EnvironmentPassBuilder>);

impl Resource for EnvironmentPasses {}

/// The renderer's existing camera uniform allocation, shared with media passes.
/// The material renderer remains the sole owner of its upload and bind group.
pub struct SceneCameraBuffer(pub acacia_gpu::GpuBufferId);

impl Resource for SceneCameraBuffer {}

#[cfg(test)]
#[path = "tests/environment_passes/mod.rs"]
mod tests;
