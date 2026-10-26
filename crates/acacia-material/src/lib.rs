pub mod advanced_plugin;
pub mod authored_features;
mod binding_layouts;
pub mod bindless;
pub mod camera_uniforms;
pub mod contact_shadows;
pub use contact_shadows::{ContactShadowConfig, ContactShadowFeature, ContactShadowOverride};
mod baked_indirect;
pub mod decal_feature;
pub mod diffusion_profile;
pub mod draw;
pub mod features;
pub mod gpu_driven_lit;
pub mod gpu_driven_unlit;
pub mod gpu_init;
pub mod instance_gpu_buffer;
pub mod light_buffer;
pub mod light_clusters;
pub mod lighting_group;
pub mod lit;
pub mod lit_plugin;
pub mod loader;
pub mod material;
pub mod material_instance;
pub mod material_shader;
pub mod object_motion;
pub mod pbr;
pub mod pbr_features;
pub mod pbr_plugin;
pub mod plugin;
pub mod project_material;
mod reflections;
pub mod retarget;
pub use reflections::{
    ReflectionBakeError, ReflectionBakeEvent, ReflectionBakeRequests, ReflectionBakeTicket,
    ReflectionProbesFeature,
};
pub mod scene_color;
mod subsurface;
pub use subsurface::SubsurfaceFeature;
mod shader_package;
#[cfg(feature = "shader-authoring")]
pub mod shader_registry;
pub mod shadow_feature;
pub mod sky_feature;
pub mod skybox_load;
pub mod sort_key;
pub mod stylized;
pub mod systems;
pub mod unlit;
mod upload_snapshot;
mod vertex_media;

pub use advanced_plugin::{AdvancedRenderingConfig, AdvancedRenderingPlugin};
pub use authored_features::register_authored_feature_constructors;
pub use bindless::{BindlessTextures, MaterialParams, BINDLESS_GROUP, DEFAULT_BINDLESS_CAPACITY};
pub use camera_uniforms::{CameraUniformBuffer, CameraUniforms};
pub use decal_feature::DecalFeature;
pub use diffusion_profile::{
    burley_radius, DiffusionProfile, DiffusionProfileLoader, DiffusionProfileTable,
    GpuDiffusionProfile, InvalidDiffusionProfile, DIFFUSION_PROFILE_ENERGY,
    DIFFUSION_PROFILE_SLOTS,
};
pub use draw::{
    create_model_bind_group, create_model_bind_group_layout, upload_image_texture,
    AuthoredDrawCommand, BindlessDraw, DefaultMaterialBindGroups, DrawCommand, DrawLists,
    GpuDrivenDraw, MaterialBindGroupStore, MaterialPassBindGroups, ModelBindGroupStore,
    MultiBatchDraw, UploadColorSpace,
};
pub use features::{OpaqueUnlitFeature, TransparentFeature};
pub use gpu_driven_lit::{
    build_gpu_driven_lit_batches, build_lit_batches, GpuDrivenLitConfig, LitBatches,
    LitGpuCullFeature, LitGpuDrivenDraw, LitGpuDrivenState,
};
pub use gpu_driven_unlit::{
    build_gpu_driven_unlit_batches, build_unlit_batches, GpuDrivenUnlitConfig, UnlitBatchInput,
    UnlitBatches, UnlitGpuCullFeature, UnlitGpuDrivenState,
};
pub use gpu_init::{init_gpu_pipeline_resources, GpuPipelineConfig, GpuPipelineInit};
pub use instance_gpu_buffer::{
    prepare_instance_buffer, InstanceGpuBuffer, DEFAULT_INSTANCE_CAPACITY, INSTANCE_DATA_SIZE,
};
pub use light_buffer::{GpuLight3D, LightBuffer3D, MAX_LIGHTS_3D};
pub use light_clusters::{
    LightClusterGpu, LightClusterParamsGpu, LightClustersConfig, LightClustersFeature,
};
pub use lighting_group::{
    Environment, LightingGroup, LightingInputs, LightingLayouts, LightingSources, LightingVariant,
    ShadowMaps,
};
pub use lit::{LitMaterial, LitMaterialUniforms, LitPipelineRes};
pub use lit_plugin::{prepare_lights, LitPlugin};
pub use loader::{MaterialLoader, PbrMaterialLoader, StylizedMaterialLoader};
pub use material::{
    AlphaMode, Material, MaterialGpuSignature, MaterialPassInfo, MaterialPassMask,
    MaterialPipelineKind, MaterialStore, SamplerFilter, SamplerWrap, TextureSampler,
    MATERIAL_FLAG_ANISOTROPY, MATERIAL_FLAG_CLEARCOAT, MATERIAL_FLAG_DOUBLE_SIDED,
    MATERIAL_FLAG_SHEEN, MATERIAL_FLAG_SPECULAR, MATERIAL_FLAG_TRANSMISSION, MATERIAL_LOBE_FLAGS,
};
pub use material_instance::{
    MaterialInstance, MaterialInstanceDescriptor, MaterialInstanceTexture, MaterialNumber,
    MaterialPropertyValue, MATERIAL_INSTANCE_SCHEMA,
};
pub use material_shader::{
    material_binding_signature, material_property_key, MaterialBlendMode, MaterialCullMode,
    MaterialDepthCompare, MaterialFrontFace, MaterialPass, MaterialPassDescriptor,
    MaterialPassPhase, MaterialProperty, MaterialPropertyDescriptor, MaterialSampler,
    MaterialSamplerDescriptor, MaterialShader, MaterialShaderDescriptor, MaterialTextureColorSpace,
    MATERIAL_SHADER_SCHEMA,
};
pub use pbr::{
    Anisotropy, Clearcoat, DeferredLightingPipelineRes, Eye, Hair, PbrMaterial,
    PbrMaterialUniforms, PbrPipelineRes, ShadingModel, ShadingPath, Sheen, Specular, Subsurface,
    Transmission,
};
pub use pbr_features::{
    DeferredLightingFeature, ForwardOpaquePbrFeature, ForwardTransmissiveFeature, GBufferFeature,
};
pub use pbr_plugin::PbrPlugin;
pub use plugin::UnlitPlugin;
pub use project_material::{
    AuthoredMaterialAsset, AuthoredMaterialGpu, AuthoredMaterialGpuStore,
    AuthoredMaterialOverrideSet, AuthoredMaterialOverrideStore, AuthoredMaterialPipelines,
    AuthoredMaterialPropertyKind, AuthoredMaterialStore,
};
pub use retarget::{retarget_material_pipelines, PipelineTarget};
pub use scene_color::{
    prepare_scene_color_target, SceneColorCopyFeature, SceneColorTarget, SCENE_COLOR_MAX_MIPS,
    SCENE_COLOR_READY,
};
#[cfg(feature = "shader-authoring")]
pub use shader_registry::SHADER_VARIANT_SETS;
pub use shadow_feature::{
    point_cube_resolution, spot_array_resolution, ShadowDepthPipelineRes, ShadowFeature,
};
pub use sky_feature::{CloudQuality, SkyFeature, SkyboxParams, SkyboxPipelineRes};
pub use skybox_load::{load_skybox_cubemap, SkyboxLoadState};
pub use sort_key::SortKey;
pub use stylized::{StylizedMaterial, StylizedMaterialUniforms, StylizedPipelineRes};
pub use systems::{collect_draw_lists, prepare_camera_uniforms, render3d_pipeline_system};
pub use unlit::{
    create_white_fallback_texture, UnlitMaterial, UnlitMaterialUniforms, UnlitPipelineRes,
};
