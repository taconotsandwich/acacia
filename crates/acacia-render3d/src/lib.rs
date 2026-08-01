//! The 3D render domain hoisted out of the dimension-neutral `acacia-render`
//! core: authored 3D components, their descriptors, and the GPU passes that
//! only a 3D scene can drive.

pub mod camera3d;
pub mod camera_serde;
pub mod camera_source3d;
pub mod components;
pub mod decal;
pub mod gpu_cull;
pub mod gpu_mesh;
pub mod ibl_brdf_lut;
pub mod ibl_irradiance;
pub mod ibl_prefilter;
pub mod indirect;
pub mod instance_buffer;
pub mod light;
pub mod lod;
pub mod mesh_filter_serde;
pub mod mesh_renderer_serde;
pub mod node_descriptors;
pub mod plugin;
pub mod shadow;
pub mod skinned_mesh;
pub mod skybox;
pub mod systems;
pub mod visibility;

pub use camera3d::{
    camera3d_viewports_into, current_render_view_from_camera3d, is_camera3d_target, Camera3D,
    CameraOverlayStack, Frustum, Projection,
};
pub use camera_serde::register_camera_descriptor;
pub use camera_source3d::{camera3d_render_source, camera3d_sources_into};
pub use components::{BillboardRenderer, MaterialId, MeshFilter, MeshRenderer};
pub use decal::{Decal, DecalChannels};
pub use gpu_cull::{GpuCullFeature, MultiBatchArgs, MultiBatchCull, TwoPhaseCull};
pub use gpu_mesh::{
    invalidate_mesh_gpu_cache_system, GpuMesh, MeshGpuStore, MeshVertexOverrideStore,
};
pub use ibl_brdf_lut::{IblBrdfLut, BRDF_LUT_SIZE};
pub use ibl_irradiance::{IblDiffuseIrradiance, IRRADIANCE_FACE_SIZE};
pub use ibl_prefilter::{IblPrefilteredEnv, PREFILTER_BASE_SIZE, PREFILTER_MIP_COUNT};
pub use indirect::{
    dispatch_indirect_draws, indirect_draw_config_from_settings, should_use_multi_draw,
    DrawIndexedIndirectArgs, IndirectDispatcher, IndirectDrawBatch, IndirectDrawBuffer,
    IndirectDrawConfig, IndirectDrawFeature, RenderPassDispatcher, INDIRECT_ARGS_STRIDE,
};
pub use instance_buffer::{extract_instance_buffer_system, InstanceBuffer, InstanceData};
pub use light::{DirectionalLight, PointLight, ShadowCaster, SpotLight};
pub use lod::{
    lod_bridge_system, lod_screen_size, lod_select_system, LodConfig, LodCrossfade, LodIndex,
};
pub use mesh_filter_serde::register_mesh_filter_descriptor;
pub use mesh_renderer_serde::register_mesh_renderer_descriptor;
pub use node_descriptors::{
    register_billboard_renderer_descriptor, register_decal_descriptor,
    register_directional_light_descriptor, register_point_light_descriptor,
    register_skinned_mesh_renderer_descriptor, register_spot_light_descriptor,
};
pub use plugin::Render3DPlugin;
pub use shadow::{
    compute_cascade_splits, compute_cascade_view_proj, CascadeData, ShadowAtlas, ShadowBuffer,
    ShadowConfig, ShadowState, MAX_CASCADES,
};
pub use skinned_mesh::{SkinInfluence, SkinnedMeshGpuStore, SkinnedMeshRenderer};
pub use skybox::Skybox;
pub use systems::frustum_cull_system;
pub use visibility::{bounding_sphere, VisibilityBitset};
