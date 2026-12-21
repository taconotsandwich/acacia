use acacia_ecs::World;
use acacia_render::RenderTargetSettings;
use acacia_render::engine::RhiRenderGraph;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};

use crate::camera_uniforms::CameraUniformBuffer;
use crate::draw::DrawLists;
use crate::lighting_group::{LightingInputs, LightingVariant};
use crate::lit::LitPipelineRes;
use crate::material::{AlphaMode, MaterialPassMask};
use crate::stylized::StylizedPipelineRes;
use crate::unlit::UnlitPipelineRes;

mod opaque;
pub(crate) mod project_material;
mod transparent;

pub use opaque::AcaciaOpaqueFeature;
pub use transparent::AcaciaTransparentFeature;
pub(crate) use transparent::TransparentSortState;

#[cfg(test)]
#[path = "tests/features/mod.rs"]
mod tests;
