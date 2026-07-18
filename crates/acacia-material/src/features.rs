use acacia_ecs::World;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::RenderTargetSettings;
use acacia_render::{dispatch_indirect_draws, IndirectDrawBuffer, WgpuPassDispatcher};
use wgpu::util::DeviceExt;

use crate::camera_uniforms::CameraUniformBuffer;
use crate::draw::{DrawLists, GpuDrivenDraw};
use crate::instance_gpu_buffer::InstanceGpuBuffer;
use crate::light_buffer::LightBuffer;
use crate::lit::LitPipelineRes;
use crate::material::{AlphaMode, MaterialPassMask, MaterialPipelineKind};
use crate::pbr::PbrPipelineRes;
use crate::stylized::StylizedPipelineRes;
use crate::unlit::{FullscreenPipelineRes, UnlitPipelineRes};

mod fullscreen;
mod opaque;
mod transparent;

pub use fullscreen::{CompositeFeature, TonemapConfig, TonemapFeature};
pub use opaque::OpaqueUnlitFeature;
pub use transparent::TransparentFeature;

#[cfg(test)]
use fullscreen::TonemapParamsGpu;
#[cfg(test)]
mod tests;
