//! The 3D render domain hoisted out of the dimension-neutral `acacia-render`
//! core: authored 3D components, their descriptors, and the GPU passes that
//! only a 3D scene can drive.

pub mod camera3d;
pub mod camera_effects;
pub mod camera_lens;
pub mod camera_selection3d;
pub mod camera_serde;
pub mod components;
pub mod decal;
pub mod environment_passes;
mod volumetric_medium;
pub use volumetric_medium::VolumetricMedium;
pub mod exposure;
pub mod gpu_cull;
pub mod gpu_mesh;
pub mod indirect;
pub mod instance_buffer;
pub mod lod;
pub mod mesh_filter_serde;
pub mod mesh_renderer_serde;
pub mod node_descriptors;
pub mod plugin;
#[cfg(feature = "shader-authoring")]
pub mod shader_registry;
pub mod skinned_mesh;
pub mod skybox;
pub mod static_instances;
pub mod systems;
pub mod visibility;

pub use camera3d::{
    camera3d_viewports_into, current_render_view_from_camera3d, is_camera3d_target,
    shutter_frame_interval, Camera3D, CameraOverlayStack, Frustum, Projection,
};
pub use camera_effects::CameraEffects;
pub use camera_lens::CameraLens;
pub use camera_selection3d::{
    main_camera3d, render_camera3d, select_main_camera3d, CaptureCamera3D, ExclusiveCamera3D,
};
pub use camera_serde::register_camera_descriptor;
mod global_illumination;
pub use global_illumination::GlobalIllumination;

pub use components::{BillboardRenderer, MaterialId, MeshFilter3D, MeshRenderer3D};
pub use decal::{Decal, DecalChannels};
pub use environment_passes::{
    CloudQuality, EnvironmentPassBuilder, EnvironmentPasses, SceneCameraBuffer,
    SkyEnvironmentUpdate,
};
pub use exposure::{
    adapt_automatic_exposure, camera3d_exposure, camera3d_exposure_mode,
    camera3d_exposure_settings, project_exposure_mode, AutomaticExposure, CameraExposure,
    ExposureMetering, ExposureOverride, ExposureSettings,
};
pub use gpu_cull::{GpuCullFeature, MultiBatchArgs, MultiBatchCull, TwoPhaseCull};
pub use gpu_mesh::{
    invalidate_mesh_gpu_cache_system, GpuMesh, MeshGpuStore, MeshVertexOverrideStore,
};
pub use indirect::{
    dispatch_indirect_draws, indirect_draw_config_from_settings, should_use_multi_draw,
    DrawIndexedIndirectArgs, IndirectDispatcher, IndirectDrawBatch, IndirectDrawBuffer,
    IndirectDrawConfig, IndirectDrawFeature, RenderPassDispatcher, INDIRECT_ARGS_STRIDE,
};
pub use instance_buffer::{extract_instance_buffer_system, InstanceBuffer, InstanceData};
pub use lod::{
    lod_bridge_system, lod_screen_size, lod_select_system, LodConfig, LodCrossfade, LodIndex,
};
pub use mesh_filter_serde::register_mesh_filter_descriptor;
pub use mesh_renderer_serde::register_mesh_renderer_descriptor;
pub use node_descriptors::{
    register_billboard_renderer_descriptor, register_decal_descriptor,
    register_skinned_mesh_renderer_descriptor,
};
pub use plugin::RenderPlugin3D;
pub use skinned_mesh::{
    depend_on_skinned_deformation, SkinInfluence, SkinnedMeshDeformFeature, SkinnedMeshDeformerGpu,
    SkinnedMeshGpuStore, SkinnedMeshRenderer3D, SKINNED_DEFORMATION_READY,
};
pub use skybox::{AuthoredSkyCubemap, SkyCubemapSource, Skybox};
pub use static_instances::{
    upload_static_instance_batches_system, InstanceRange, StaticInstanceBatch,
    StaticInstanceBatches, StaticInstanceDraw, StaticInstanceOwner,
    MODEL_BIND_GROUP_LAYOUT_ENTRIES,
};
pub use systems::frustum_cull_system;
pub use visibility::{bounding_sphere, VisibilityBitset3D};
