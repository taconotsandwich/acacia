use acacia_core::MaterialPipelineKind;
use acacia_ecs::World;
use acacia_render::RenderTargetSettings;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render3d::{IndirectDrawBuffer, RenderPassDispatcher, dispatch_indirect_draws};

use crate::camera_uniforms::CameraUniformBuffer;
use crate::draw::{DrawLists, GpuDrivenDraw};
use crate::lighting_group::{LightingInputs, LightingVariant};
use crate::lit::LitPipelineRes;
use crate::material::{AlphaMode, MaterialPassMask};
use crate::pbr::PbrPipelineRes;
use crate::stylized::StylizedPipelineRes;
use crate::unlit::UnlitPipelineRes;

mod opaque;
pub(crate) mod project_material;
mod transparent;

pub use opaque::OpaqueUnlitFeature;
pub use transparent::TransparentFeature;

#[cfg(test)]
#[path = "tests/features/mod.rs"]
mod tests;
