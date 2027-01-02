#![forbid(unsafe_code)]

pub mod allocator;
pub mod builder;
pub mod camera;
pub mod camera_overrides;
mod camera_rect;
pub mod camera_source;
pub mod capabilities;
mod color_vision;
pub mod compile;
pub mod config;
pub mod context;
pub mod convergence;
pub mod cookie_atlas;
pub mod culling;
pub mod debug;
pub mod depth_resolve;
pub mod driver;
pub mod engine;
pub mod error;
pub mod execute;
pub mod feature;
pub mod filters;
mod frame_passes;
pub mod frame_target;
mod frame_views;
#[cfg(feature = "profiler-gpu")]
pub mod gpu_profiler;
pub(crate) mod graph;
mod graphics;
mod graphics_blit;
#[cfg(feature = "immediate")]
pub mod immediate;
pub mod jitter;
pub mod keyed_sort;
pub mod material;
pub mod motion;
mod output_stage;
pub mod pass;
mod persistent_buffer;
pub mod pipeline;
pub mod pipeline_events;
pub use persistent_buffer::PersistentBuffer;
pub mod plugin;
pub mod reactive;
pub mod render_graph;
pub mod render_texture_asset;
pub mod resource;
pub mod screen;
pub mod script_feature;
pub mod settings;
#[cfg(feature = "shader-authoring")]
pub mod shader_registry;
pub mod sort_key;
pub mod sort_layers;
pub mod target_settings;
mod texture_resolve;
pub mod texture_upload;
pub mod timestamp_frame;
pub mod view_history;
pub mod world_text;

pub use allocator::{PhysicalResource, ResourceAllocations};
pub use builder::PassBuilder;
pub use camera::{
    AcaciaRenderer2D, AcaciaRenderer2DId, AcaciaRenderer3D, AcaciaRenderer3DId, CameraClearMode, CameraRef,
    CameraRenderType, CameraTargetTextureProvider, CameraTargetValidator, CameraViewport, CameraViewportPixels,
    CameraViewportProvider, CameraViewportProviders, CurrentRenderCamera, CurrentRenderView, RenderViewSpace,
    WindowMainCameraProvider, collect_camera_target_textures, collect_camera_viewports, is_camera_target,
    window_main_camera,
};
pub use camera_overrides::{CameraRenderOverrides, register_camera_render_overrides_descriptor};
pub use camera_rect::camera_pass_rect;
pub use camera_source::CameraSourceKind;
pub use capabilities::MultiviewSupport;
pub use color_vision::{ColorVision, ColorVisionDeficiency, ColorVisionError, ColorVisionFilter, ColorVisionMode};
pub use compile::{CompiledGraph, ResourceLifetime};
#[cfg(feature = "authoring")]
pub use config::ProjectRendererCompileError;
pub use config::{
    AcaciaRenderFeatureConfig, AcaciaRendererConfig, DepthRenderTargetFormat, FeatureSettingError,
    HdrRenderTargetFormat, LdrRenderTargetFormat, RenderConfigError, RenderTargetConfig,
};
pub use context::{ComputePassContext, RenderPassContext, RenderResources};
pub use convergence::{RenderConvergence, camera_is_converged};
pub use cookie_atlas::{
    AtlasRect, COOKIE_ATLAS_IDLE_EVICT_FRAMES, CookieAtlas, CookieAtlasError, CookieAtlasPacker, CookieAtlasStats,
    CookieKey, CookieStamp, LIGHT_COOKIE_ATLAS_PADDING, LIGHT_COOKIE_ATLAS_SIZE, LIGHT_COOKIE_MAX_SLOT_SIZE,
    clamped_cookie_extent,
};
pub use culling::{CullingParams, CullingResults, KindCuller};
pub use depth_resolve::{DepthResolveGpu, prepare_depth_resolve_gpu};
pub use driver::{
    AcaciaRenderPipeline, AcaciaRenderPipelineFrame, KindCameras, PrepareRenderFrame, PrepareRenderOutput,
    RenderBeforeCameras, RenderFrame, RenderGraphExecuteError, RenderOutputDescriptor, RenderOutputPreparers,
    RenderPipelineCallback, RenderPipelineDiagnostics, RenderPipelineHost, RenderPipelineOverrideDiagnostic,
    RenderPipelineOverrideError, RenderPipelineOverridePolicy, clear_render_pipeline_host, draws_scene,
    drive_render_pipeline, frame_render_camera_by_address, install_render_pipeline, install_render_pipeline_host,
    output_render_extent, render_pipeline_system,
};
pub use error::RenderGraphError;
pub use feature::{
    AcaciaRenderFeature, NativeRenderFeature, PipelineSlot, PipelineWarmupError, RenderPassEvent, RenderingPath,
    RenderingPaths,
};
pub use filters::{
    BlurAxis, BlurBorderMode, ColorMatrixAlphaMode, ColorMatrixSpec, FilterGpu, FilterGpuCell, FilterGpuError,
    FilterKind, FilterMask, FilterMaskMode, FilterMaskResource, FilterRegion, FilterTarget, FilterUniformSlot,
    FilterUniforms, SeparableBlurSpec, ShadowSpec, prepare_filter_gpu,
};
pub use frame_passes::frame_schedules_feature;
pub use frame_target::{
    FRAME_TARGET_GRAPH_OUTPUT, FrameTarget, FrameTargetDescriptor, FrameTargetError, FrameTargetKind,
    graph_output_format,
};
pub use frame_views::{
    FrameRenderViews, PlannedRenderView, WIRE_BOX_EDGES, aabb_corners, frustum_corners_world, hiz_mip_count_from_bytes,
    hiz_mip_dims,
};
#[cfg(feature = "profiler-gpu")]
pub use gpu_profiler::GpuProfiler;
pub use graphics::{Graphics, GraphicsDeviceLimits, GraphicsError, MsaaSampleCount};
#[cfg(feature = "immediate")]
pub use immediate::{
    AcaciaImmediateDepthFeature, AcaciaImmediateOverlayFeature, AcaciaSelectionOutlineFeature, ImmediateDrawGpu,
    OutlineKind, OutlineShape, OutlineStyle, SelectionOutline, prepare_immediate_draw_gpu,
};
pub use pass::{MultiviewConfig, PassId, PassKind, StencilPassConfig};
pub use pipeline::{
    AcaciaRenderer, CameraRenderers, CurrentPipelineWarmTarget, PipelineWarmPass, unit_quad_vertex_buffer_layout,
};
pub use pipeline_events::{
    RenderPipelineEvent, RenderPipelineEventCallback, RenderPipelineEventKind, RenderPipelineEvents,
    clear_render_pipeline_event_host, install_render_pipeline_event_host,
};
pub use plugin::RenderCorePlugin;
pub use render_graph::{
    BlitDesc, BlurDesc, ClearDesc, ComputeDispatchDesc, ComputePassBuilder, DrawMeshDesc, GraphBufferDesc,
    GraphBufferHandle, GraphTextureDesc, GraphTextureHandle, GraphTextureSize, PrimitiveTopology, RasterPassBuilder,
    RenderGraph, RenderGraphContext, RenderSortCriteria, RenderStateBlock, RendererListDesc,
};
pub use render_texture_asset::TargetTextureError;
pub use resource::{ResourceSizing, VirtualResourceDesc, VirtualResourceId};
pub use screen::ScreenSize;
pub use script_feature::{
    AcaciaRenderCamera, RegisteredScriptFeatures, ScriptFeatureCallback, ScriptFeatureHost,
    ScriptFeatureSubmissionError, install_script_feature_host, register_host_render_feature, register_render_feature,
};
pub use settings::{AcaciaRenderPipelineAsset, AcaciaRenderQualityLevel};
pub use sort_layers::{SortLayerSettings, SortLayers, UnknownSortLayer};
pub use target_settings::RenderTargetSettings;
pub use texture_resolve::{
    ResolvedTexturePixels, TextureResolveError, resolve_rgba8_pixels, resolve_sampled, texture_asset_handle,
};
pub use timestamp_frame::TimestampFrame;
pub use view_history::{
    CurrentViewHistory, ViewHistoryStore, ViewKey, ViewShape, ViewState, ViewTarget, end_view_history_frame,
};
pub use world_text::{
    AcaciaWorldTextFeature, FontAssets, TextRenderer, TextRendererError, WORLD_TEXT_FEATURE_ID, WorldTextDrawEntry,
    WorldTextDrawList, WorldTextGpu, collect_visible_world_text_entries, draw_world_text_entry,
    draw_world_text_entry_in_view, font_asset_sync_system, register_text_renderer_descriptor,
    world_text_gpu_upload_system, world_text_prepare_system,
};

pub mod script;

#[cfg(test)]
use acacia_gpu as gpu;
#[cfg(test)]
#[path = "tests/test_logs.rs"]
mod test_logs;
#[cfg(test)]
#[allow(dead_code)]
#[path = "../../acacia-gpu/src/tests/support/backend.rs"]
mod timestamp_test_support;

mod zones;
pub use zones::CurrentRenderZones;

mod capture;
pub use capture::SCENE_COLOR_GRAPH_TEXTURE;
pub mod environment_effects;
pub use environment_effects::EnvironmentEffects;

mod scene_color;

mod screen_capture;
pub use screen_capture::ScreenCaptureRequests;
