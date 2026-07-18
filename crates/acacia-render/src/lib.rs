pub mod allocator;
pub mod builder;
pub mod camera;
pub mod camera_serde;
pub mod camera_source;
pub mod compile;
pub mod components;
pub mod config;
pub mod context;
pub mod cutscene;
pub mod debug;
pub mod decal;
pub mod error;
pub mod execute;
pub mod feature;
pub mod frame_target;
pub mod gpu_cull;
pub mod gpu_mesh;
#[cfg(feature = "profiler-gpu")]
pub mod gpu_profiler;
pub mod graph;
pub mod ibl_brdf_lut;
pub mod ibl_irradiance;
pub mod ibl_prefilter;
pub mod immediate;
pub mod indirect;
pub mod instance_buffer;
pub mod light;
pub mod lod;
pub mod mesh_filter_serde;
pub mod mesh_renderer_serde;
pub mod node_descriptors;
pub mod pass;
pub mod pipeline;
pub mod plugin;
pub mod resource;
pub mod screen;
pub mod settings;
pub mod shader_registry;
pub mod shadow;
pub mod skinned_mesh;
pub mod skybox;
pub mod systems;
pub mod target_settings;
pub mod visibility;

pub use allocator::{PhysicalResource, ResourceAllocations};
pub use builder::PassBuilder;
pub use camera::{
    collect_camera_viewports, is_camera_target, Camera3D, CameraClearMode, CameraOverlayStack,
    CameraRenderType, CameraTargetValidator, CameraViewport, CameraViewportPixels,
    CameraViewportProvider, CameraViewportProviders, CurrentRenderCamera, CurrentRenderView,
    Frustum, Projection, RenderViewSpace,
};
pub use camera_serde::register_camera_descriptor;
pub use camera_source::{
    collect_camera_sources, CameraRenderSource, CameraSourceKind, CameraSourceProvider,
    CameraSourceProviders,
};
pub use compile::{CompiledGraph, ResourceLifetime};
pub use components::{BillboardRenderer, MaterialId, MeshFilter, MeshRenderer};
pub use config::{FeatureConfig, FeatureRegistry, PipelineConfig, RenderTargetConfig};
pub use context::{ComputePassContext, RenderPassContext, RenderResources};
pub use cutscene::VideoCutscene;
pub use decal::{Decal, DecalChannels};
pub use error::RenderGraphError;
pub use feature::{PipelineSlot, RenderFeature};
pub use frame_target::{
    FrameTarget, FrameTargetDescriptor, FrameTargetKind, FRAME_TARGET_GRAPH_OUTPUT,
};
pub use gpu_cull::{
    two_phase_cull_phase1_source, two_phase_cull_phase2_source, GpuCullFeature, MultiBatchArgs,
    MultiBatchCull, TwoPhaseCull,
};
pub use gpu_mesh::{
    invalidate_mesh_gpu_cache_system, GpuMesh, MeshGpuStore, MeshVertexOverrideStore,
};
#[cfg(feature = "profiler-gpu")]
pub use gpu_profiler::GpuProfiler;
pub use graph::RenderGraph;
pub use ibl_brdf_lut::{IblBrdfLut, BRDF_LUT_SIZE};
pub use ibl_irradiance::{IblDiffuseIrradiance, IRRADIANCE_FACE_SIZE};
pub use ibl_prefilter::{IblPrefilteredEnv, PREFILTER_BASE_SIZE, PREFILTER_MIP_COUNT};
pub use immediate::{
    clear_immediate_draw_queue, prepare_immediate_draw_gpu, ImmediateDepthFeature,
    ImmediateDrawGpu, ImmediateDrawLayer, ImmediateDrawQueue, ImmediateOverlayFeature,
    ImmediatePrimitiveBatch, ImmediateVertex,
};
pub use indirect::{
    dispatch_indirect_draws, should_use_multi_draw, DrawIndexedIndirectArgs, IndirectDispatcher,
    IndirectDrawBatch, IndirectDrawBuffer, IndirectDrawConfig, IndirectDrawFeature,
    WgpuPassDispatcher, INDIRECT_ARGS_STRIDE,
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
pub use pass::{MultiviewConfig, PassId, PassKind, StencilPassConfig};
pub use pipeline::RenderPipeline;
pub use plugin::{RenderCorePlugin, RenderGraphPlugin};
pub use resource::{ResourceSizing, VirtualResourceDesc, VirtualResourceId};
pub use screen::ScreenSize;
pub use settings::RenderPipelineSettings;
pub use shadow::{
    compute_cascade_splits, compute_cascade_view_proj, CascadeData, MultiviewSupport, ShadowAtlas,
    ShadowBuffer, ShadowConfig, ShadowState, MAX_CASCADES,
};
pub use skinned_mesh::{SkinInfluence, SkinnedMeshGpuStore, SkinnedMeshRenderer};
pub use skybox::Skybox;
pub use systems::frustum_cull_system;
pub use target_settings::RenderTargetSettings;
pub use visibility::{bounding_sphere, VisibilityBitset};
