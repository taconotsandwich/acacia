//! The 3D render domain hoisted out of the dimension-neutral `acacia-render`
//! core: authored 3D components, their descriptors, and the GPU passes that
//! only a 3D scene can drive.

#![forbid(unsafe_code)]

mod zone_overrides;

pub mod camera3d;
pub mod camera_lens;
pub mod camera_selection3d;
pub mod camera_serde;
pub mod components;
pub mod decal;
pub mod engine;
pub mod environment_passes;
mod volumetric_medium;
pub use volumetric_medium::VolumetricMedium;
pub mod exposure;
pub mod gpu_cull;
pub mod gpu_mesh;
pub mod indirect;
pub mod instance_buffer;
pub mod instance_table;
pub mod instanced_mesh;
pub mod lod;
pub mod material_overrides;
pub mod mesh_filter_serde;
pub mod mesh_pool;
pub mod mesh_ref;
pub mod mesh_renderer_serde;
#[cfg(feature = "navigation-3d")]
pub mod navigation;
pub mod node_descriptors;
pub mod object_uniforms;
pub mod plugin;
pub mod runtime_mesh;
#[cfg(feature = "shader-authoring")]
pub mod shader_registry;
pub mod skinned_mesh;
pub mod skybox;
pub mod static_instances;
pub mod systems;
pub mod visibility;

pub use camera_lens::CameraLens;
pub use camera_selection3d::{
    CaptureCamera3D, ExclusiveCamera3D, active_camera_frustum, main_camera_3d, render_camera_3d,
    render_camera_3d_frustum, select_main_camera_3d,
};
pub use camera_serde::register_camera_descriptor;
pub use camera3d::{
    Camera3D, Camera3DError, CameraOverlayStack, ProjectionType, camera_3d_viewports_into,
    current_render_view_from_camera_3d, is_camera_3d_target, shutter_frame_interval,
};
mod global_illumination;
pub use global_illumination::GlobalIllumination;

pub use components::{BillboardRenderer, BillboardRendererError, Material, MaterialId, MeshFilter, MeshRenderer};
pub use decal::{Decal, DecalChannels};
pub use environment_passes::{
    CloudQuality, EnvironmentPassBuilder, EnvironmentPasses, EnvironmentPrepareError, SceneCameraBuffer,
    SkyEnvironmentUpdate,
};
pub use exposure::{
    AutomaticExposure, CameraExposure, ExposureMetering, ExposureOverride, ExposureSettings, adapt_automatic_exposure,
    camera_3d_exposure, camera_3d_exposure_for_query, camera_3d_exposure_mode, camera_3d_zone_query,
    project_exposure_mode,
};
pub use gpu_cull::{AcaciaGpuCullFeature, MultiBatchArgs, MultiBatchCull, TwoPhaseCull};
pub use gpu_mesh::{GpuMesh, MeshGpuStore, MeshVertexOverrideStore, invalidate_mesh_gpu_cache_system};
pub use indirect::{
    AcaciaIndirectDrawFeature, CULL_SEGMENT_INSTANCES, CulledDraws, DrawIndexedIndirectArgs, INDIRECT_ARGS_STRIDE,
    IndirectDispatcher, IndirectDrawBatch, IndirectDrawBuffer, IndirectDrawConfig, RenderPassDispatcher,
    dispatch_indirect_draws, should_use_multi_draw, supports_indirect_first_instance,
};
pub use instance_buffer::{
    INSTANCE_FLAG_BILLBOARD, INSTANCE_FLAG_NO_RECEIVE_SHADOWS, INSTANCE_FLAGS_MASK, INSTANCE_MAX_OVERRIDE_SLOT,
    INSTANCE_OVERRIDE_SLOT_SHIFT, InstanceBuffer, InstanceData, billboard_bounding_radius, billboard_extents,
    billboard_instance_matrix, hash_material_id, instance_low_flags, instance_override_slot, pack_instance_flags,
    sanitize_billboard_size,
};
pub use instance_table::{
    INSTANCE_TABLE_LAYOUT_ENTRIES, InstanceTable, InstanceTableRemovals, create_instance_records_binding,
    create_instance_table_layout, install_instance_table, sync_instance_table, upload_instance_table,
};
pub use instanced_mesh::{
    InstanceSpace, InstancedMeshError, InstancedMeshRenderer, MAX_INSTANCED_MESH_INSTANCES,
    register_instanced_mesh_renderer_descriptor,
};
pub use lod::{LodConfig, LodCrossfade, LodIndex, lod_bridge_system, lod_screen_size, lod_select_system};
pub use material_overrides::material_property_keys::{
    lit_material_keys, pbr_material_keys, stylized_material_keys, unlit_material_keys,
};
pub use material_overrides::{MaterialOverrideError, MaterialOverrides, MaterialPropertyKey};
pub use mesh_filter_serde::register_mesh_filter_descriptor;
pub use mesh_pool::{FreeSpan, MeshPool, SpanAllocator, next_pool_capacity};
pub use mesh_ref::{MeshKind, MeshRef};
pub use mesh_renderer_serde::register_mesh_renderer_descriptor;
pub use node_descriptors::{
    register_billboard_renderer_descriptor, register_decal_descriptor, register_skinned_mesh_renderer_descriptor,
};
pub use object_uniforms::ObjectUniformTable;
pub use plugin::RenderPlugin3D;
pub use runtime_mesh::{
    MeshData, RuntimeMesh, RuntimeMeshEntry, RuntimeMeshError, RuntimeMeshHandle, RuntimeMeshRegistry,
};
pub use skinned_mesh::{
    AcaciaSkinnedMeshDeformFeature, MorphTargetDeltas, MorphTargetSet, MorphTargetSource, MorphWeight,
    SKINNED_DEFORMATION_READY, SkinnedMeshDeformerGpu, SkinnedMeshGpuStore, SkinnedMeshPipelineError,
    SkinnedMeshRenderer, depend_on_skinned_deformation,
};
pub use skybox::{AuthoredSkyCubemap, SkyCubemapSource, Skybox};
pub use static_instances::{
    InstanceRange, StaticInstanceBatch, StaticInstanceBatches, StaticInstanceDraw, StaticInstanceOwner,
    upload_static_instance_batches_system,
};
pub use systems::frustum_cull_system;
pub use visibility::{VisibilityBitset3D, bounding_sphere, render_bounding_sphere};

pub mod script;
