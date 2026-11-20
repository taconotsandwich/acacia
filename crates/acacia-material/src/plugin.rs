use acacia_app::{App, Plugin};
use acacia_ecs::{Phase, World};
use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice, SamplerCache, TextureStore};
use acacia_light3d::shadow::{ShadowConfig, ShadowState};
use acacia_loader::AssetServer;
use acacia_post::{
    CompositeFeature, ExposureMeterFeature, TemporalAaFeature, TonemapFeature,
    adapt_camera_exposure, install_exposure_meter, read_back_view_luminance,
};
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render::{
    ImmediateDepthFeature, ImmediateOverlayFeature, RenderOutputPreparers, RenderPipeline,
    RenderTargetSettings,
};
use acacia_render3d::{
    IndirectDrawBuffer, InstanceBuffer, MeshGpuStore, SkinnedMeshDeformFeature,
    SkinnedMeshDeformerGpu, SkinnedMeshGpuStore, VisibilityBitset3D,
    invalidate_mesh_gpu_cache_system,
};
use acacia_shader::ShaderVariantCache;

use crate::diffusion_profile::{DiffusionProfileLoader, DiffusionProfileTable};
use crate::draw::{
    DefaultMaterialBindGroups, DrawLists, MaterialBindGroupStore, ModelBindGroupStore,
};
use crate::features::{OpaqueUnlitFeature, TransparentFeature};
use crate::gpu_driven_unlit::{
    GpuDrivenUnlitConfig, UnlitGpuCullFeature, build_gpu_driven_unlit_batches,
};
use crate::instance_gpu_buffer::prepare_instance_buffer;
use crate::light_clusters::LightClustersFeature;
use crate::loader::{
    MaterialInstanceLoader, MaterialLoader, MaterialShaderLoader, PbrMaterialLoader,
    StylizedMaterialLoader,
};
use crate::material::MaterialStore;
use crate::object_motion::{OBJECT_MOTION, ObjectMotionFeature, prepare_object_motion};
use crate::pbr_features::{
    DeferredLightingFeature, DepthNormalPrepassFeature, ForwardOpaquePbrFeature,
    ForwardTransmissiveFeature, GBufferFeature,
};
use crate::project_material::{
    AuthoredMaterialGpuStore, AuthoredMaterialOverrideStore, AuthoredMaterialStore,
    prepare_authored_material_gpu,
};
use crate::retarget::retarget_material_pipelines;
use crate::scene_color::{SceneColorCopyFeature, prepare_scene_color_target};
use crate::shadow_feature::{ShadowFeature, prepare_shadow_output, prepare_shadows};
use crate::sky_feature::SkyFeature;
use crate::systems::{
    collect_draw_lists, prepare_camera_uniforms, prepare_static_instance_layout,
    render3d_pipeline_system, sync_referenced_material_assets, upload_output_camera_uniforms,
};

/// Unlit rendering plugin. Registers all shared rendering infrastructure
/// and the unlit forward pass + tonemap + composite features.
pub struct UnlitPlugin;

impl Plugin for UnlitPlugin {
    fn build(&self, app: &mut App) {
        acacia_zone::register_zone_override::<crate::ContactShadowOverride>(&mut app.world);
        acacia_node::ScenePreparers::register(&mut app.world, crate::warm_scene);
        // Register shared resources (infrastructure from 6g)
        app.add_resource(MaterialStore::new());
        app.add_resource(AuthoredMaterialStore::new());
        app.add_resource(AuthoredMaterialOverrideStore::new());
        app.add_resource(AuthoredMaterialGpuStore::new());
        app.add_resource(DiffusionProfileTable::new());
        app.add_resource(MeshGpuStore::new());
        app.add_resource(ModelBindGroupStore::new());
        app.add_resource(crate::shadow_feature::ShadowCasters::default());
        app.add_resource(MaterialBindGroupStore::new());
        app.add_resource(VisibilityBitset3D::new());
        app.add_resource(InstanceBuffer::new());
        app.add_resource(IndirectDrawBuffer::new());
        // GPU-driven unlit toggle (default on). When enabled, the PreRender
        // `BuildGpuDrivenUnlitBatches` system below routes eligible visible
        // unlit opaque draws through the GPU-driven batch path (multi-batch
        // cull + bindless `multi_draw_indexed_indirect`); when disabled, or when
        // a frame is not fully eligible, that system removes its resources and
        // the legacy per-entity unlit path runs byte-identically.
        if app.world.get_resource::<GpuDrivenUnlitConfig>().is_none() {
            app.add_resource(GpuDrivenUnlitConfig::default());
        }

        let mut preparers = app
            .world
            .remove_resource::<acacia_render::RenderOutputPreparers>()
            .unwrap_or_default();
        preparers.register(&[], prepare_shadow_output);
        preparers.register(&[OBJECT_MOTION], prepare_object_motion);
        app.world.insert_resource(preparers);

        // Ensure RenderPipeline exists
        if app.world.get_resource::<RenderPipeline>().is_none() {
            app.add_resource(RenderPipeline::new());
        }

        // Register constructors for every authored feature this render3d package
        // owns. UnlitPlugin is the base plugin every render3d composition adds, so
        // the registry mirrors the compiled package composition by construction.
        crate::register_authored_feature_constructors(RenderFeatureConstructorRegistry::ensure_in(
            &mut app.world,
        ));

        // Ensure AssetServer exists and register the material loader
        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }
        {
            let server = app.world.resource_mut::<AssetServer>();
            server.register_loader(MaterialLoader);
            server.register_loader(PbrMaterialLoader);
            server.register_loader(StylizedMaterialLoader);
            server.register_loader(MaterialShaderLoader);
            server.register_loader(MaterialInstanceLoader);
            server.register_loader(DiffusionProfileLoader);
        }

        // GPU pipeline resources: create CameraUniformBuffer, pipeline
        // resources, default materials, etc. when a GpuDevice is available.
        // Falls back to a default DrawLists when no GPU is present.
        Self::try_init_gpu(&mut app.world);
        install_exposure_meter(&mut app.world);

        // Add features to the render pipeline
        let pipeline = app.world.resource_mut::<RenderPipeline>();
        pipeline.add_feature(Box::new(SkinnedMeshDeformFeature));
        pipeline.add_feature(Box::new(ShadowFeature));
        // Every lit pass after it shades the lights its pixel's cluster lists.
        pipeline.add_feature(Box::new(LightClustersFeature::new()));
        pipeline.add_feature(Box::new(GBufferFeature));
        // The forward paths' stand-in for the G-buffer the screen-space
        // features read, drawn only while one draws. It precedes the depth
        // copy and SSAO, which the advanced plugin inserts before deferred
        // lighting.
        pipeline.add_feature(Box::new(DepthNormalPrepassFeature));
        pipeline.add_feature(Box::new(DeferredLightingFeature));
        // Frustum-only multi-batch GPU cull for the unlit forward pass. Adds the
        // `gpu_cull` passes only when `BuildGpuDrivenUnlitBatches` published an
        // `UnlitGpuDrivenState` this frame; otherwise it adds nothing and the
        // graph is byte-identical to the legacy pipeline. Must precede
        // `OpaqueUnlitFeature` so its `instance_data`/`visible_instances`/
        // `indirect_args` outputs are available to the GPU-driven draw branch.
        pipeline.add_feature(Box::new(UnlitGpuCullFeature::default()));
        pipeline.add_feature(Box::new(OpaqueUnlitFeature));
        // Forward-extended opaque PBR pass. Registered after deferred lighting
        // and the opaque forward pass so its lobe shading composites over the
        // deferred `hdr` result, and before the skybox / transparent passes so
        // its depth-written geometry occludes them. On the deferred path only
        // materials with more lobes than the G-buffer holds route here; with
        // none the pass runs empty and returns immediately.
        pipeline.add_feature(Box::new(ForwardOpaquePbrFeature));
        // The motion of the objects that moved, over the depth every opaque
        // pass above drew, for the outputs a feature samples it in.
        pipeline.add_feature(Box::new(ObjectMotionFeature));
        pipeline.add_feature(Box::new(SkyFeature::default()));
        // Scene-color snapshot + forward transmissive pass. The snapshot
        // reads `hdr` after every opaque contributor (deferred lighting,
        // forward opaque, skybox - the skybox must be visible through glass),
        // and the transmissive pass consumes its `scene_color_ready` token,
        // so the pair is edge-ordered between skybox and transparent. Scenes
        // without transmissive materials record zero dispatches/draws and
        // render byte-identically.
        pipeline.add_feature(Box::new(SceneColorCopyFeature));
        pipeline.add_feature(Box::new(ForwardTransmissiveFeature));
        // Forward transparent pass for alpha-blend materials (unlit/lit/pbr/
        // stylized). It reads the depth produced by the opaque passes and blends
        // into `hdr` after the skybox but before tonemap, so back-to-front blend
        // draws (e.g. translucent selection boxes) composite over the opaque
        // scene. Without it, blend draws are collected into
        // `DrawLists::transparent` but no pass ever consumes that list, so they
        // render nothing while opaque/cutoff draws (handled by the unlit/gbuffer
        // forward passes) are unaffected.
        pipeline.add_feature(Box::new(TransparentFeature));
        // Meters the `hdr` the scene passes above drew, for the cameras that
        // expose automatically, before the display-referred immediate draws
        // and the post effects; it adds nothing for the other cameras.
        pipeline.add_feature(Box::new(ExposureMeterFeature));
        pipeline.add_feature(Box::new(ImmediateDepthFeature));
        pipeline.add_feature(Box::new(TemporalAaFeature::new()));
        pipeline.add_feature(Box::new(TonemapFeature::new()));
        pipeline.add_feature(Box::new(CompositeFeature));
        pipeline.add_feature(Box::new(ImmediateOverlayFeature));
        let history_index = ["acacia::exposure", "acacia::immediate_depth"]
            .into_iter()
            .filter_map(|id| pipeline.feature_index(id))
            .min()
            .expect("LitPlugin registers a scene/post boundary");
        pipeline.insert_feature(
            history_index,
            Box::new(acacia_post::ssr::SsrSceneHistoryFeature),
        );

        app.schedule.add_exclusive_system_to_set(
            Phase::PreRender,
            "SyncDiffusionProfiles",
            crate::diffusion_profile::sync_diffusion_profiles,
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "SyncMaterialAssets",
            "SyncDiffusionProfiles",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "SyncDiffusionProfiles",
            "PrepareAuthoredMaterials",
        );
        // Register PreRender systems (ordered after FrustumCull from RenderPlugin3D)
        // The pipelines follow the target settings before anything this frame
        // makes bind groups from their layouts or draws with them.
        app.schedule.add_exclusive_system_to_set(
            Phase::PreRender,
            "RetargetMaterialPipelines",
            retarget_material_pipelines,
        );
        // Exclusive: a camera's exposure reads the project's default mode,
        // the EV100 automatic exposure adapted to and the frame clock.
        app.schedule.add_exclusive_system_to_set(
            Phase::PreRender,
            "PrepareCameraUniforms",
            prepare_camera_uniforms,
        );
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "InvalidateMeshGpuCache",
            invalidate_mesh_gpu_cache_system,
        );
        app.schedule
            .add_system_to_set(Phase::PreRender, "CollectDrawLists", collect_draw_lists);
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "SyncMaterialAssets",
            sync_referenced_material_assets,
        );
        app.schedule.add_exclusive_system_to_set(
            Phase::PreRender,
            "PrepareAuthoredMaterials",
            prepare_authored_material_gpu,
        );
        app.schedule
            .add_system_to_set(Phase::PreRender, "PrepareShadows", prepare_shadows);
        // GPU upload of the InstanceBuffer happens here. The CPU buffer is
        // populated by `extract_instance_buffer_system` (registered by
        // RenderPlugin3D) earlier in PreRender; this system mirrors it to
        // the GPU `InstanceGpuBuffer` so render passes can bind it at group 2.
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "PrepareInstanceBuffer",
            prepare_instance_buffer,
        );

        // Build the GPU-driven unlit batch resources (or clear them) from the
        // freshly-collected draw lists + visibility. Exclusive so it observes
        // the output of every PreRender system above (CollectDrawLists,
        // ExtractInstanceBuffer, PrepareInstanceBuffer) and runs before the
        // Render-phase graph build. It only acts when `GpuDrivenUnlitConfig` is
        // enabled and the frame's visible unlit opaque draws are all eligible.
        app.schedule
            .add_exclusive_system(Phase::PreRender, build_gpu_driven_unlit_batches);

        // Create/resize the scene-color snapshot pyramid for the forward
        // transmissive pass. Exclusive (and registered after the systems
        // above) so it observes CollectDrawLists' output and only allocates
        // the pyramid when the frame actually has transmissive draws.
        app.schedule
            .add_exclusive_system(Phase::PreRender, prepare_scene_color_target);

        // Register the exclusive render pipeline system in the Render phase
        app.schedule
            .add_exclusive_system(Phase::Render, render3d_pipeline_system);
        // Each output a Camera3D draws uploads the camera's uniforms once the
        // driver has resolved its view against the view's history.
        let mut preparers = app
            .world
            .remove_resource::<RenderOutputPreparers>()
            .unwrap_or_default();
        preparers.register(&[], upload_output_camera_uniforms);
        preparers.register(
            &["acacia::ssr"],
            acacia_post::ssr_temporal::prepare_ssr_output,
        );
        app.world.insert_resource(preparers);

        app.schedule.add_system_to_set(
            Phase::PreRender,
            "PrepareStaticInstanceLayout",
            prepare_static_instance_layout,
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "RetargetMaterialPipelines",
            "PrepareStaticInstanceLayout",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "PrepareStaticInstanceLayout",
            "UploadStaticInstances",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "UploadStaticInstances",
            "CollectDrawLists",
        );

        // Once the frame is submitted, read back the luminance the meter
        // measured and adapt each Automatic camera towards it.
        app.schedule.add_frame_end_system(read_back_view_luminance);
        app.schedule.add_frame_end_system(adapt_camera_exposure);

        // Ordering: FrustumCull -> PrepareCameraUniforms -> InvalidateMeshGpuCache -> CollectDrawLists -> PrepareShadows
        app.schedule.configure_set_order(
            Phase::PreRender,
            "RetargetMaterialPipelines",
            "PrepareCameraUniforms",
        );
        app.schedule
            .configure_set_order(Phase::PreRender, "FrustumCull", "PrepareCameraUniforms");
        app.schedule.configure_set_order(
            Phase::PreRender,
            "PrepareCameraUniforms",
            "InvalidateMeshGpuCache",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "InvalidateMeshGpuCache",
            "SyncMaterialAssets",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "SyncMaterialAssets",
            "PrepareAuthoredMaterials",
        );
        app.schedule.configure_set_order(
            Phase::PreRender,
            "PrepareAuthoredMaterials",
            "CollectDrawLists",
        );
        app.schedule
            .configure_set_order(Phase::PreRender, "CollectDrawLists", "PrepareShadows");
        // CollectDrawLists rebuilds the final sorted instance records after
        // RenderPlugin3D's extraction pass. Upload only that final layout.
        app.schedule.configure_set_order(
            Phase::PreRender,
            "CollectDrawLists",
            "PrepareInstanceBuffer",
        );
    }
}

impl UnlitPlugin {
    /// Create GPU pipeline resources when a GpuDevice is available.
    /// When no GpuDevice is present (e.g. headless tests), only a default
    /// DrawLists is inserted.
    fn try_init_gpu(world: &mut World) {
        if world.get_resource::<GpuDevice>().is_none()
            || world.get_resource::<BufferStore>().is_none()
            || world.get_resource::<TextureStore>().is_none()
            || world.get_resource::<BindGroupStore>().is_none()
            || world.get_resource::<SamplerCache>().is_none()
            || world.get_resource::<ShaderVariantCache>().is_none()
        {
            // No complete GPU context is available; keep headless render
            // systems able to run by inserting the CPU-side draw-list resource.
            world.insert_resource(DrawLists::new());
            return;
        }

        let shadow_config = world
            .get_resource::<ShadowConfig>()
            .map(|config| config.clone())
            .unwrap_or_default();
        let target_settings = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default();
        let shaders = world
            .get_resource::<ShaderVariantCache>()
            .expect("shader cache presence checked")
            .library()
            .clone();

        // Remove stores temporarily to avoid borrow conflicts with World
        let gpu = world.remove_resource::<GpuDevice>().unwrap();
        let mut buffers = world.remove_resource::<BufferStore>().unwrap();
        let mut textures = world.remove_resource::<TextureStore>().unwrap();
        let mut bind_groups = world.remove_resource::<BindGroupStore>().unwrap();
        let mut samplers = world.remove_resource::<SamplerCache>().unwrap();

        let init = crate::gpu_init::init_gpu_pipeline_resources(
            &gpu,
            &shaders,
            &mut buffers,
            &mut textures,
            &mut bind_groups,
            &mut samplers,
            crate::gpu_init::GpuPipelineConfig {
                shadow: &shadow_config,
                target: &target_settings,
            },
        );
        let skinned_deformer = SkinnedMeshDeformerGpu::from_library(&gpu, &shaders);

        // Re-insert GPU stores
        world.insert_resource(gpu);
        world.insert_resource(buffers);
        world.insert_resource(textures);
        world.insert_resource(bind_groups);
        world.insert_resource(samplers);

        let init = init.unwrap_or_else(|error| {
            panic!("material GPU initialization rejected baked shader packages: {error}")
        });
        let skinned_deformer = skinned_deformer.unwrap_or_else(|error| {
            panic!("skinned mesh GPU initialization rejected baked shader packages: {error}")
        });
        let mut skinned_store = world
            .remove_resource::<SkinnedMeshGpuStore>()
            .unwrap_or_default();
        skinned_store.install_deformer(skinned_deformer);
        world.insert_resource(skinned_store);
        let default_materials = DefaultMaterialBindGroups {
            unlit: init.default_material_bg,
            lit: init.default_lit_material_bg,
            pbr: init.default_pbr_material_bg,
            stylized: init.default_stylized_material_bg,
            unlit_layout: init.material_bg_layout,
            lit_layout: init.lit_material_bg_layout,
            pbr_layout: init.pbr_material_bg_layout,
            stylized_layout: init.stylized_material_bg_layout,
            model_layout: init.model_bg_layout,
            white_texture: init.white_fallback_texture,
            material_sampler: init.material_sampler,
        };

        // Insert pipeline resources
        acacia_post::AtmosphereApplyPipelines::install(world);
        world.insert_resource(acacia_render3d::SceneCameraBuffer(init.camera_ub.buffer));
        world.insert_resource(init.camera_ub);
        world.insert_resource(init.unlit_pipeline);
        world.insert_resource(init.lit_pipeline);
        world.insert_resource(init.draw_lists);
        world.insert_resource(acacia_light3d::SceneLightBuffer(init.light_buffer.buffer));
        world.insert_resource(init.light_buffer);
        world.insert_resource(init.lighting_group);
        world.insert_resource(init.instance_gpu_buffer);
        world.insert_resource(init.pbr_pipeline);
        world.insert_resource(init.stylized_pipeline);
        world.insert_resource(init.deferred_lighting_pipeline);
        let shadow_uniform_handle = init.shadow_depth_pipeline.shadow_uniform_buffer;
        world.insert_resource(init.shadow_depth_pipeline);
        world.insert_resource(crate::shadow_feature::LocalShadowMaps::default());
        world.insert_resource(acacia_light3d::shadow::ShadowUniformBuffer {
            buffer: shadow_uniform_handle,
        });
        world.insert_resource(default_materials);
        if world.get_resource::<ShadowConfig>().is_none() {
            world.insert_resource(ShadowConfig::default());
        }
        if world.get_resource::<ShadowState>().is_none() {
            world.insert_resource(ShadowState::default());
        }
        if world.get_resource::<RenderTargetSettings>().is_none() {
            world.insert_resource(RenderTargetSettings::default());
        }
    }
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
