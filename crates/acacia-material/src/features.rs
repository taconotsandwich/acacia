use acacia_ecs::World;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::RenderTargetSettings;
use acacia_render3d::{dispatch_indirect_draws, IndirectDrawBuffer, RenderPassDispatcher};

use crate::camera_uniforms::CameraUniformBuffer;
use crate::draw::{DrawLists, GpuDrivenDraw};
use crate::instance_gpu_buffer::InstanceGpuBuffer;
use crate::light_buffer::LightBuffer3D;
use crate::lit::LitPipelineRes;
use crate::material::{AlphaMode, MaterialPassMask, MaterialPipelineKind};
use crate::pbr::PbrPipelineRes;
use crate::stylized::StylizedPipelineRes;
use crate::unlit::UnlitPipelineRes;

mod opaque;
mod project_material;
mod transparent;

pub use opaque::OpaqueUnlitFeature;
pub use transparent::TransparentFeature;

#[cfg(test)]
#[path = "tests/features/mod.rs"]
mod tests;
