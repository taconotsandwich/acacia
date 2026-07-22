pub mod allocator;
pub mod builder;
pub mod camera;
#[cfg(feature = "render3d")]
pub mod camera3d;
#[cfg(feature = "render3d")]
pub mod camera_serde;
pub mod camera_source;
pub mod capabilities;
pub mod compile;
#[cfg(feature = "render3d")]
pub mod components;
pub mod config;
pub mod context;
pub mod debug;
#[cfg(feature = "render3d")]
pub mod decal;
pub mod driver;
pub mod error;
pub mod execute;
pub mod feature;
pub mod frame_target;
#[cfg(feature = "render3d")]
pub mod gpu_cull;
#[cfg(feature = "render3d")]
pub mod gpu_mesh;
#[cfg(feature = "profiler-gpu")]
pub mod gpu_profiler;
pub mod graph;
#[cfg(feature = "render3d")]
pub mod ibl_brdf_lut;
#[cfg(feature = "render3d")]
pub mod ibl_irradiance;
#[cfg(feature = "render3d")]
pub mod ibl_prefilter;
#[cfg(feature = "immediate")]
pub mod immediate;
#[cfg(feature = "render3d")]
pub mod indirect;
#[cfg(feature = "render3d")]
pub mod instance_buffer;
#[cfg(feature = "render3d")]
pub mod light;
#[cfg(feature = "render3d")]
pub mod lod;
#[cfg(feature = "render3d")]
pub mod mesh_filter_serde;
#[cfg(feature = "render3d")]
pub mod mesh_renderer_serde;
#[cfg(feature = "render3d")]
pub mod node_descriptors;
pub mod pass;
pub mod pipeline;
pub mod plugin;
pub mod resource;
pub mod screen;
pub mod settings;
#[cfg(feature = "shader-authoring")]
pub mod shader_registry;
#[cfg(feature = "render3d")]
pub mod shadow;
#[cfg(feature = "render3d")]
pub mod skinned_mesh;
#[cfg(feature = "render3d")]
pub mod skybox;
#[cfg(feature = "render3d")]
pub mod systems;
pub mod target_settings;
#[cfg(feature = "render3d")]
pub mod visibility;

pub use allocator::{PhysicalResource, ResourceAllocations};
pub use builder::PassBuilder;
pub use camera::{
    collect_camera_viewports, is_camera_target, CameraClearMode, CameraRenderType,
    CameraTargetValidator, CameraViewport, CameraViewportPixels, CameraViewportProvider,
    CameraViewportProviders, CurrentRenderCamera, CurrentRenderView, RenderViewSpace,
};
#[cfg(feature = "render3d")]
pub use camera3d::{
    camera3d_viewports_into, is_camera3d_target, Camera3D, CameraOverlayStack, Frustum, Projection,
};
#[cfg(feature = "render3d")]
pub use camera_serde::register_camera_descriptor;
#[cfg(feature = "render3d")]
pub use camera_source::camera3d_sources_into;
pub use camera_source::{
    collect_camera_sources, CameraRenderSource, CameraSourceKind, CameraSourceProvider,
    CameraSourceProviders,
};
pub use capabilities::MultiviewSupport;
pub use compile::{CompiledGraph, ResourceLifetime};
#[cfg(feature = "render3d")]
pub use components::{BillboardRenderer, MaterialId, MeshFilter, MeshRenderer};
pub use config::{FeatureConfig, FeatureRegistry, PipelineConfig, RenderTargetConfig};
pub use context::{ComputePassContext, RenderPassContext, RenderResources};
#[cfg(feature = "render3d")]
pub use decal::{Decal, DecalChannels};
pub use driver::{
    drive_render_pipeline, render_pipeline_system, RenderOutputDescriptor, RenderPipelineFrame,
};
pub use error::RenderGraphError;
pub use feature::{PipelineSlot, RenderFeature};
pub use frame_target::{
    FrameTarget, FrameTargetDescriptor, FrameTargetKind, FRAME_TARGET_GRAPH_OUTPUT,
};
#[cfg(feature = "render3d")]
pub use gpu_cull::{GpuCullFeature, MultiBatchArgs, MultiBatchCull, TwoPhaseCull};
#[cfg(feature = "render3d")]
pub use gpu_mesh::{
    invalidate_mesh_gpu_cache_system, GpuMesh, MeshGpuStore, MeshVertexOverrideStore,
};
#[cfg(feature = "profiler-gpu")]
pub use gpu_profiler::GpuProfiler;
pub use graph::RenderGraph;
#[cfg(feature = "render3d")]
pub use ibl_brdf_lut::{IblBrdfLut, BRDF_LUT_SIZE};
#[cfg(feature = "render3d")]
pub use ibl_irradiance::{IblDiffuseIrradiance, IRRADIANCE_FACE_SIZE};
#[cfg(feature = "render3d")]
pub use ibl_prefilter::{IblPrefilteredEnv, PREFILTER_BASE_SIZE, PREFILTER_MIP_COUNT};
#[cfg(feature = "immediate")]
pub use immediate::{
    clear_immediate_draw_queue, prepare_immediate_draw_gpu, ImmediateDepthFeature,
    ImmediateDrawGpu, ImmediateDrawLayer, ImmediateDrawQueue, ImmediateOverlayFeature,
    ImmediatePrimitiveBatch, ImmediateVertex,
};
#[cfg(feature = "render3d")]
pub use indirect::{
    dispatch_indirect_draws, should_use_multi_draw, DrawIndexedIndirectArgs, IndirectDispatcher,
    IndirectDrawBatch, IndirectDrawBuffer, IndirectDrawConfig, IndirectDrawFeature,
    RenderPassDispatcher, INDIRECT_ARGS_STRIDE,
};
#[cfg(feature = "render3d")]
pub use instance_buffer::{extract_instance_buffer_system, InstanceBuffer, InstanceData};
#[cfg(feature = "render3d")]
pub use light::{DirectionalLight, PointLight, ShadowCaster, SpotLight};
#[cfg(feature = "render3d")]
pub use lod::{
    lod_bridge_system, lod_screen_size, lod_select_system, LodConfig, LodCrossfade, LodIndex,
};
#[cfg(feature = "render3d")]
pub use mesh_filter_serde::register_mesh_filter_descriptor;
#[cfg(feature = "render3d")]
pub use mesh_renderer_serde::register_mesh_renderer_descriptor;
#[cfg(feature = "render3d")]
pub use node_descriptors::{
    register_billboard_renderer_descriptor, register_decal_descriptor,
    register_directional_light_descriptor, register_point_light_descriptor,
    register_skinned_mesh_renderer_descriptor, register_spot_light_descriptor,
};
pub use pass::{MultiviewConfig, PassId, PassKind, StencilPassConfig};
pub use pipeline::RenderPipeline;
#[cfg(feature = "render3d")]
pub use plugin::Render3DPlugin;
pub use plugin::RenderCorePlugin;
pub use resource::{ResourceSizing, VirtualResourceDesc, VirtualResourceId};
pub use screen::ScreenSize;
pub use settings::RenderPipelineSettings;
#[cfg(feature = "render3d")]
pub use shadow::{
    compute_cascade_splits, compute_cascade_view_proj, CascadeData, ShadowAtlas, ShadowBuffer,
    ShadowConfig, ShadowState, MAX_CASCADES,
};
#[cfg(feature = "render3d")]
pub use skinned_mesh::{SkinInfluence, SkinnedMeshGpuStore, SkinnedMeshRenderer};
#[cfg(feature = "render3d")]
pub use skybox::Skybox;
#[cfg(feature = "render3d")]
pub use systems::frustum_cull_system;
pub use target_settings::RenderTargetSettings;
#[cfg(feature = "render3d")]
pub use visibility::{bounding_sphere, VisibilityBitset};
