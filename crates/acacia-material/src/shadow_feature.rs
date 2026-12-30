use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, Resource, World, WorldTransform3D};
use acacia_gpu::{
    BindGroupStore, BufferStore, FrameUploadBatch, GpuBindGroupLayoutId, GpuBufferId, GpuDevice, StreamedBuffers,
};
use acacia_light3d::shadow::{
    CLIPPED_SHADOW_VIEW_PROJ, CascadeData, LightShadowSlots, LocalShadowData, LocalShadowKind, MAX_CASCADES,
    MAX_LOCAL_SHADOW_SLOTS, MAX_POINT_SHADOWS, MAX_SPOT_SHADOWS, POINT_CUBE_ARRAY_LAYERS, POINT_SHADOW_FACE_COUNT,
    SPOT_MULTIVIEW_VIEWS, SPOT_MULTIVIEW_WINDOWS, ShadowBias, ShadowBuffer, ShadowConfig, ShadowState,
    area_light_active_cube_faces, compute_cascade_splits, compute_cascade_view_proj, compute_point_cube_face_view_proj,
    compute_shadow_atlas_layout, compute_spot_light_view_proj, shadow_tile_uv_rect, shadow_tile_viewport,
};
use acacia_light3d::{DirectionalLight3D, DiscLight, PointLight3D, RectLight, SpotLight3D};
use acacia_mesh::SurfaceVertex;
use acacia_render::MultiviewSupport;
use acacia_render::context::RenderResources;
use acacia_render::engine::RhiRenderGraph;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};
use acacia_render3d::{Camera3D, ExclusiveCamera3D};
use glam::{Mat4, Vec3, Vec4};

use crate::light_buffer::MAX_LIGHTS_3D;
use crate::material::MaterialPassMask;
use acacia_gpu::UploadSnapshot;

mod casters;
mod local_maps;
mod local_passes;
mod output;
mod pipeline;
mod prepare;
mod render;
mod settings;

pub use casters::ShadowCasters;
use casters::draw_culled_shadow_casters;
pub(crate) use local_maps::LocalShadowMaps;
pub(crate) use output::{prepare_shadow_output, restore_cascades};
pub use pipeline::ShadowDepthPipelineRes;
pub(crate) use prepare::prepare_shadows;
pub use render::AcaciaShadowFeature;
#[cfg(test)]
pub(crate) use settings::shadow_config;
pub(crate) use settings::{apply_shadow_options, apply_shadow_settings, output_shadow_config};

#[cfg(test)]
use acacia_render::frustum_corners_world;
#[cfg(test)]
use output::view_depth_to_ndc;

#[cfg(test)]
#[path = "tests/shadow_feature/mod.rs"]
mod tests;

/// Per-layer resolution (square) of the directional cascade depth array used by
/// the multiview path. Matches the atlas tile size a single cascade would get
/// in the fallback path, so shadow detail is identical between the two paths.
pub fn cascade_array_resolution(config: &ShadowConfig, cascade_count: u32) -> u32 {
    let layout = compute_shadow_atlas_layout(config.atlas_size.max(1), cascade_count.max(1));
    layout.tile_size.max(1)
}

/// Per-face resolution of the persistent point-light shadow cube array.
/// The configured atlas size and local slot budget determine its detail.
pub fn point_cube_resolution(config: &ShadowConfig) -> u32 {
    let layout = compute_shadow_atlas_layout(config.atlas_size.max(1), MAX_LOCAL_SHADOW_SLOTS as u32);
    layout.tile_size.max(1)
}

/// Per-light stride (in bytes) of the cube-face view-projection uniform buffer.
///
/// Each point light's six face VPs (`6 * 64` bytes) are bound as a non-dynamic
/// uniform sub-range; the binding offset must be a multiple of the device's
/// `min_uniform_buffer_offset_alignment`, so the per-light block is padded up to
/// that alignment.
fn point_cube_vp_stride(gpu: &GpuDevice) -> u64 {
    let block = (POINT_SHADOW_FACE_COUNT as u64) * std::mem::size_of::<[[f32; 4]; 4]>() as u64;
    let align = gpu.min_uniform_buffer_offset_alignment().max(1) as u64;
    block.div_ceil(align) * align
}

/// Per-layer resolution of the persistent spot-light shadow array.
/// The configured atlas size and local slot budget determine its detail.
pub fn spot_array_resolution(config: &ShadowConfig) -> u32 {
    let layout = compute_shadow_atlas_layout(config.atlas_size.max(1), MAX_LOCAL_SHADOW_SLOTS as u32);
    layout.tile_size.max(1)
}

/// Per-window stride (in bytes) of the spot view-projection uniform buffer.
///
/// Each multiview spot pass binds one window's `SPOT_MULTIVIEW_VIEWS` VPs
/// (`SPOT_MULTIVIEW_VIEWS * 64` bytes) as a non-dynamic uniform sub-range; the
/// binding offset must be a multiple of the device's
/// `min_uniform_buffer_offset_alignment`, so the per-window block is padded up to
/// that alignment.
fn spot_vp_stride(gpu: &GpuDevice) -> u64 {
    let block = (SPOT_MULTIVIEW_VIEWS as u64) * std::mem::size_of::<[[f32; 4]; 4]>() as u64;
    let align = gpu.min_uniform_buffer_offset_alignment().max(1) as u64;
    block.div_ceil(align) * align
}

fn supports_multiview_views(gpu: &GpuDevice, view_count: u32) -> bool {
    gpu.supports_multiview() && gpu.max_multiview_view_count() >= view_count
}
