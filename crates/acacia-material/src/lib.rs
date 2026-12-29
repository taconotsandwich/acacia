#![forbid(unsafe_code)]

mod zone_overrides;
pub use zone_overrides::ZoneOverrides;

pub mod advanced_plugin;
pub mod authored_features;
mod binding_layouts;
pub mod bindless;
pub mod camera_uniforms;
pub mod contact_shadows;
pub use contact_shadows::{AcaciaContactShadowFeature, ContactShadowConfig, ContactShadowOverride};
mod baked_indirect;
pub mod decal_feature;
pub mod diffusion_profile;
pub mod draw;
pub mod engine;
pub mod features;
mod gbuffer_contract;
pub mod gpu_init;
pub mod light_buffer;
pub mod light_clusters;
pub mod light_cookies;
pub mod lighting_group;
pub mod lit;
pub mod lit_plugin;
pub mod loader;
pub mod material;
pub mod object_motion;
pub mod opaque_batches;
pub mod pbr;
pub mod pbr_features;
pub mod pbr_plugin;
pub mod plugin;
pub mod project_material;
mod reflections;
pub mod render_graph_executor;
pub mod retarget;
pub use reflections::{
    AcaciaReflectionProbesFeature, ReflectionBakeError, ReflectionBakeEvent, ReflectionBakeRequestError,
    ReflectionBakeRequests, ReflectionBakeTicket,
};
pub mod scene_color;
mod subsurface;
pub use subsurface::AcaciaSubsurfaceFeature;
#[cfg(feature = "graph-authoring")]
pub mod shader_graph_compiler;
mod shader_package;
#[cfg(feature = "shader-authoring")]
pub mod shader_registry;
#[cfg(feature = "graph-authoring")]
pub mod shader_subgraph;
pub mod shadow_feature;
pub mod sky_feature;
pub mod skybox_load;
pub mod sort_key;
pub mod stylized;
mod surface_programs;
pub mod systems;
pub mod unlit;
mod vertex_media;

pub use advanced_plugin::{AdvancedRenderingConfig, AdvancedRenderingPlugin};
pub use authored_features::register_authored_feature_constructors;
pub use bindless::{BINDLESS_GROUP, BindlessTextures, DEFAULT_BINDLESS_CAPACITY, MaterialParams};
pub use camera_uniforms::{CameraUniformBuffer, CameraUniforms};
pub use decal_feature::AcaciaDecalFeature;
pub use diffusion_profile::{
    DIFFUSION_PROFILE_ENERGY, DIFFUSION_PROFILE_SLOTS, DiffusionProfile, DiffusionProfileLoader, DiffusionProfileTable,
    GpuDiffusionProfile, InvalidDiffusionProfile, burley_radius,
};
pub use draw::{
    AuthoredDrawCommand, DefaultMaterialBindGroups, DrawCommand, DrawLists, DrawShader, MaterialBindGroupStore,
    MaterialPassBindGroups, upload_image_texture,
};
pub use features::{AcaciaOpaqueFeature, AcaciaTransparentFeature};
pub use gpu_init::{GpuPipelineConfig, GpuPipelineInit, init_gpu_pipeline_resources};
pub use light_buffer::{GpuLight3D, LIGHT_FLAG_CLOUD_SHADOW, LightBuffer3D, MAX_LIGHTS_3D};
pub use light_clusters::{AcaciaLightClustersFeature, LightClusterGpu, LightClusterParamsGpu, LightClustersConfig};
pub use light_cookies::{
    GpuLightCookie, LightCookieTable, LightCookies3D, MAX_LIGHT_COOKIE_SLOTS, prepare_light_cookies,
};
pub use lighting_group::{
    Environment, LightingGroup, LightingInputs, LightingLayouts, LightingSources, LightingVariant, ShadowMaps,
};
pub use lit::{LitMaterial, LitMaterialUniforms, LitPipelineRes};
pub use lit_plugin::{LitPlugin, prepare_lights};
pub use loader::{MaterialLoader, PbrMaterialLoader, StylizedMaterialLoader};
pub use material::{
    MATERIAL_FLAG_ANISOTROPY, MATERIAL_FLAG_CLEARCOAT, MATERIAL_FLAG_DOUBLE_SIDED, MATERIAL_FLAG_SHEEN,
    MATERIAL_FLAG_SPECULAR, MATERIAL_FLAG_TRANSMISSION, MATERIAL_LOBE_FLAGS, Material, MaterialGpuSignature,
    MaterialIdentity, MaterialPassInfo, MaterialPassMask, MaterialStore,
};
pub use opaque_batches::{AcaciaOpaqueCompactionFeature, OpaqueBatches, OpaqueBucket};
pub use pbr::{
    Anisotropy, Clearcoat, DeferredLightingPipelineRes, Eye, Hair, PbrMaterial, PbrMaterialUniforms, PbrPass,
    PbrPipelineRes, PbrProgramPipelines, PbrSelection, PbrVariantKey, ShadingModel, ShadingPath, Sheen, Specular,
    Subsurface, Transmission,
};
pub use pbr_features::{
    AcaciaDeferredLightingFeature, AcaciaForwardOpaquePbrFeature, AcaciaForwardTransmissiveFeature,
    AcaciaGBufferFeature,
};
pub use pbr_plugin::PbrPlugin;
pub use plugin::UnlitPlugin;
pub use project_material::{
    AuthoredMaterialAsset, AuthoredMaterialGpu, AuthoredMaterialGpuStore, AuthoredMaterialIdentity,
    AuthoredMaterialPipelines, AuthoredMaterialStore,
};
pub use retarget::{PipelineTarget, retarget_material_pipelines};
pub use scene_color::{
    AcaciaSceneColorCopyFeature, SCENE_COLOR_MAX_MIPS, SCENE_COLOR_READY, SceneColorTarget, prepare_scene_color_target,
};
#[cfg(feature = "graph-authoring")]
pub use shader_graph_compiler::ShaderGraphCompiler;
#[cfg(feature = "shader-authoring")]
pub use shader_registry::SHADER_VARIANT_SETS;
#[cfg(feature = "graph-authoring")]
pub use shader_subgraph::{
    SHADER_SUBGRAPH_SCHEMA, ShaderSubgraph, ShaderSubgraphDecodeError, ShaderSubgraphPortDefault,
    ShaderSubgraphPortDescriptor, ShaderSubgraphValueType,
};
pub use shadow_feature::{AcaciaShadowFeature, ShadowDepthPipelineRes, point_cube_resolution, spot_array_resolution};
pub use sky_feature::{AcaciaSkyFeature, CloudQuality, SkyboxParams, SkyboxPipelineRes};
pub use skybox_load::{SkyboxLoadState, load_skybox_cubemap};
pub use sort_key::SortKey;
pub use stylized::{StylizedMaterial, StylizedMaterialUniforms, StylizedPipelineRes};
pub use systems::{collect_draw_lists, prepare_camera_uniforms};
pub use unlit::{
    UnlitMaterial, UnlitMaterialUniforms, UnlitPipelineRes, UnlitProgramPipelines, create_white_fallback_texture,
};

mod warmup;
pub use warmup::{ScenePipelineWarmup, SceneWarmupError, warm_scene};

pub mod script;
pub mod surface_variants;
