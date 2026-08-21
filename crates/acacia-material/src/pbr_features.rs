use acacia_ecs::World;
use acacia_light3d::{IblBrdfLut, IblDiffuseIrradiance, IblPrefilteredEnv, PREFILTER_MIP_COUNT};
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::RenderTargetSettings;
use acacia_render3d::skybox::Skybox;
use acacia_render3d::{dispatch_indirect_draws, IndirectDrawBuffer, RenderPassDispatcher};

use crate::camera_uniforms::CameraUniformBuffer;
use crate::draw::DrawLists;
use crate::instance_gpu_buffer::InstanceGpuBuffer;
use crate::light_buffer::LightBuffer3D;
use crate::material::MaterialPassMask;
use crate::pbr::{DeferredLightingPipelineRes, PbrPipelineRes};
use crate::scene_color::{SceneColorTarget, SCENE_COLOR_READY};
use crate::shadow_feature::ShadowDepthPipelineRes;

mod deferred;
mod forward_opaque;
mod gbuffer;
mod transmissive;

pub use deferred::DeferredLightingFeature;
pub use forward_opaque::ForwardOpaquePbrFeature;
pub use gbuffer::GBufferFeature;
pub use transmissive::ForwardTransmissiveFeature;

#[cfg(test)]
#[path = "tests/pbr_features/mod.rs"]
mod tests;
