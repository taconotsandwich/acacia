use acacia_app::{App, Plugin};
use acacia_ecs::{Phase, World};
use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice, SamplerCache, TextureStore};
use acacia_light3d::shadow::{ShadowConfig, ShadowState};
use acacia_loader::AssetServer;
use acacia_post::{
    AcaciaCompositeFeature, AcaciaExposureMeterFeature, AcaciaTemporalAntiAliasingFeature, AcaciaTonemapFeature,
    adapt_camera_exposure, install_exposure_meter, read_back_view_luminance,
};
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render::target_settings::MultisampledTargetFormats;
use acacia_render::{
    AcaciaImmediateDepthFeature, AcaciaImmediateOverlayFeature, AcaciaRenderer, CameraRenderers, CameraSourceKind,
    RenderOutputPreparers, RenderTargetSettings,
};
use acacia_render3d::{
    AcaciaSkinnedMeshDeformFeature, IndirectDrawBuffer, InstanceBuffer, MeshGpuStore, SkinnedMeshDeformerGpu,
    SkinnedMeshGpuStore, VisibilityBitset3D, invalidate_mesh_gpu_cache_system,
};
use acacia_shader::ShaderVariantCache;

use crate::decal_feature::codec::DECAL_SCRATCH;
use crate::diffusion_profile::{DiffusionProfileLoader, DiffusionProfileTable};
use crate::draw::{
    DefaultMaterialBindGroups, DrawLists, MaterialBindGroupStore, ObjectMaterialStore, prepare_object_materials,
};
use crate::features::{AcaciaOpaqueFeature, AcaciaTransparentFeature, TransparentSortState};
use crate::gbuffer_contract::GBUFFER_ATTACHMENTS;
use crate::light_clusters::AcaciaLightClustersFeature;
use acacia_render::material::{MaterialInstanceLoader, MaterialShaderLoader};

use crate::loader::{MaterialLoader, PbrMaterialLoader, StylizedMaterialLoader};
use crate::material::MaterialStore;
use crate::object_motion::{AcaciaObjectMotionFeature, OBJECT_MOTION, prepare_object_motion};
use crate::opaque_batches::{AcaciaOpaqueCompactionFeature, OpaqueBatches, build_opaque_batches};
use crate::pbr_features::{
    AcaciaDeferredLightingFeature, AcaciaDepthNormalPrepassFeature, AcaciaForwardHiZFeature,
    AcaciaForwardOpaquePbrFeature, AcaciaForwardTransmissiveFeature, AcaciaGBufferFeature, AcaciaGBufferPhase2Feature,
    AcaciaPhase1DepthCopyFeature,
};
use crate::project_material::{AuthoredMaterialGpuStore, AuthoredMaterialStore, prepare_authored_material_gpu};
use crate::retarget::retarget_material_pipelines;
use crate::scene_color::{AcaciaSceneColorCopyFeature, prepare_scene_color_target};
use crate::shadow_feature::{AcaciaShadowFeature, prepare_shadow_output, prepare_shadows};
use crate::sky_feature::AcaciaSkyFeature;
use crate::systems::{
    PublishedMaterials, collect_draw_lists, prepare_camera_uniforms, prepare_instance_table, publish_material_layouts,
    sync_referenced_material_assets, upload_output_camera_uniforms,
};

/// Unlit rendering plugin. Registers all shared rendering infrastructure
/// and the unlit forward pass + tonemap + composite features.
pub struct UnlitPlugin;

impl Plugin for UnlitPlugin {
    fn build(&self, app: &mut App) {
        crate::ZoneOverrides::register(&mut app.world);
        acacia_node::ScenePreparers::register(&mut app.world, |world| {
            crate::warm_scene(world)?;
            Ok(())
        });
        // Register shared resources (infrastructure from 6g)
        app.add_resource(MaterialStore::new());
        app.add_resource(AuthoredMaterialStore::new());
        app.add_resource(AuthoredMaterialGpuStore::new());
        app.add_resource(DiffusionProfileTable::new());
        app.add_resource(MeshGpuStore::new());
        app.add_resource(crate::shadow_feature::ShadowCasters::default());
        app.add_resource(MaterialBindGroupStore::new());
        app.add_resource(ObjectMaterialStore::default());
        if app
            .world
            .get_resource::<acacia_render3d::ObjectUniformTable>()
            .is_none()
        {
            app.add_resource(acacia_render3d::ObjectUniformTable::new());
        }
        app.add_resource(PublishedMaterials::default());
        app.add_resource(VisibilityBitset3D::new());
        app.add_resource(InstanceBuffer::new());
        app.add_resource(IndirectDrawBuffer::new());
        app.add_resource(OpaqueBatches::empty());
        app.add_resource(TransparentSortState::default());

        let mut preparers = app
            .world
            .remove_resource::<acacia_render::RenderOutputPreparers>()
            .unwrap_or_default();
        preparers.register(&[], prepare_shadow_output);
        preparers.register(&[OBJECT_MOTION], prepare_object_motion);
        app.world.insert_resource(preparers);

        // The depth-normal prepass attaches a part of the G-buffer.
        MultisampledTargetFormats::register(
            &mut app.world,
            GBUFFER_ATTACHMENTS
                .iter()
                .map(|attachment| attachment.format)
                .chain(DECAL_SCRATCH.map(|(_, format)| format)),
        );

        // Ensure AcaciaRenderer exists
        if app.world.get_resource::<AcaciaRenderer>().is_none() {
            app.add_resource(AcaciaRenderer::new());
        }

        // Register every authored feature this render3d package owns.
        // UnlitPlugin is the base plugin every render3d composition adds, so
        // the registry mirrors the compiled package composition by
        // construction. A 3D renderer's shadow settings apply whenever the
        // renderers are assembled with it as the Camera3D default, or it is
        // applied in place of the live one.
        crate::register_authored_feature_constructors(&mut RenderFeatureConstructorRegistry::ensure_in(&mut app.world));
        if app.world.get_resource::<CameraRenderers>().is_none() {
            app.add_resource(CameraRenderers::default());
        }
        app.world
            .resource_mut::<CameraRenderers>()
            .register_kind_settings(CameraSourceKind::Camera3D, crate::shadow_feature::apply_shadow_settings);
        if app.world.get_resource::<acacia_light3d::Shadows>().is_none() {
            app.add_resource(acacia_light3d::Shadows::default());
        }
        app.schedule
            .add_exclusive_system(Phase::EarlyUpdate, crate::shadow_feature::apply_shadow_options);

        // Ensure AssetServer exists and register the material loader
        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }
        {
            let mut server = app.world.resource_mut::<AssetServer>();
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
        Self::init_gpu(&mut app.world);
        app.add_resource(acacia_render::engine::RenderGraphMaterialExecutor::new(
            std::sync::Arc::new(crate::render_graph_executor::MaterialRenderGraphExecutor::new()),
        ));
        install_exposure_meter(&mut app.world);

        // Add features to the render pipeline
        let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
        pipeline.add_feature(Box::new(AcaciaSkinnedMeshDeformFeature));
        pipeline.add_feature(Box::new(AcaciaShadowFeature));
        // Every lit pass after it shades the lights its pixel's cluster lists.
        pipeline.add_feature(Box::new(AcaciaLightClustersFeature::new()));
        pipeline.add_feature(Box::new(AcaciaOpaqueCompactionFeature::new()));
        pipeline.add_feature(Box::new(AcaciaGBufferFeature));
        // Two-phase Deferred split: copy phase-1 depth into `depth_linear`,
        // rebuild the conservative max-depth HiZ pyramid, then update HiZ
        // history and recover disocclusions into loaded G-buffer attachments.
        pipeline.add_feature(Box::new(AcaciaPhase1DepthCopyFeature));
        pipeline.add_feature(Box::new(acacia_post::AcaciaHiZBuildFeature::new()));
        pipeline.add_feature(Box::new(AcaciaGBufferPhase2Feature::default()));
        // The forward paths' stand-in for the G-buffer the screen-space
        // features read, drawn only while one draws. It precedes the depth
        // copy and SSAO, which the advanced plugin adds after the G-buffer,
        // before deferred lighting.
        pipeline.add_feature(Box::new(AcaciaDepthNormalPrepassFeature));
        pipeline.add_feature(Box::new(AcaciaDeferredLightingFeature));
        pipeline.add_feature(Box::new(AcaciaOpaqueFeature));
        // Forward-extended opaque PBR pass. Drawn after deferred lighting
        // and the opaque forward pass so its lobe shading composites over the
        // deferred `hdr` result, and before the skybox / transparent passes so
        // its depth-written geometry occludes them. On the deferred path only
        // materials with more lobes than the G-buffer holds route here; with
        // none the pass runs empty and returns immediately.
        pipeline.add_feature(Box::new(AcaciaForwardOpaquePbrFeature));
        pipeline.add_feature(Box::new(AcaciaForwardHiZFeature::default()));
        // The motion of the objects that moved, over the depth every opaque
        // pass above drew, for the outputs a feature samples it in.
        pipeline.add_feature(Box::new(AcaciaObjectMotionFeature));
        pipeline.add_feature(Box::new(AcaciaSkyFeature::default()));
        // Scene-color snapshot + forward transmissive pass. The snapshot
        // reads `hdr` after every opaque contributor (deferred lighting,
        // forward opaque, skybox - the skybox must be visible through glass),
        // and the transmissive pass consumes its `scene_color_ready` token,
        // so the pair is edge-ordered between skybox and transparent. Scenes
        // without transmissive materials record zero dispatches/draws and
        // render byte-identically.
        pipeline.add_feature(Box::new(AcaciaSceneColorCopyFeature));
        pipeline.add_feature(Box::new(AcaciaForwardTransmissiveFeature));
        // Forward transparent pass for alpha-blend materials (unlit/lit/pbr/
        // stylized). It reads the depth produced by the opaque passes and blends
        // into `hdr` after the skybox but before tonemap, so back-to-front blend
        // draws (e.g. translucent selection boxes) composite over the opaque
        // scene. Without it, blend draws are collected into
        // `DrawLists::transparent` but no pass ever consumes that list, so they
        // render nothing while opaque/cutoff draws (handled by the unlit/gbuffer
        // forward passes) are unaffected.
        pipeline.add_feature(Box::new(AcaciaTransparentFeature));
        // Meters the `hdr` the scene passes above drew, for the cameras that
        // expose automatically, before the display-referred immediate draws
        // and the post effects; it adds nothing for the other cameras.
        pipeline.add_feature(Box::new(AcaciaExposureMeterFeature));
        pipeline.add_feature(Box::new(AcaciaImmediateDepthFeature));
        pipeline.add_feature(Box::new(AcaciaTemporalAntiAliasingFeature::new()));
        pipeline.add_feature(Box::new(AcaciaTonemapFeature::new()));
        pipeline.add_feature(Box::new(acacia_render::AcaciaWorldTextFeature::new("ldr", true)));
        pipeline.add_feature(Box::new(AcaciaCompositeFeature));
        pipeline.add_feature(Box::new(AcaciaImmediateOverlayFeature));
        pipeline.add_feature(Box::new(acacia_post::ssr::history::AcaciaSsrSceneHistoryFeature));

        app.schedule.add_exclusive_system_to_set(
            Phase::PreRender,
            "SyncDiffusionProfiles",
            crate::diffusion_profile::sync_diffusion_profiles,
        );
        app.schedule
            .configure_set_order(Phase::PreRender, "SyncMaterialAssets", "SyncDiffusionProfiles");
        app.schedule
            .configure_set_order(Phase::PreRender, "SyncDiffusionProfiles", "PrepareAuthoredMaterials");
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
        app.schedule
            .add_exclusive_system_to_set(Phase::PreRender, "PrepareCameraUniforms", prepare_camera_uniforms);
        app.schedule
            .configure_set_order(Phase::PreRender, "PrepareZones", "PrepareCameraUniforms");
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "InvalidateMeshGpuCache",
            invalidate_mesh_gpu_cache_system,
        );
        app.schedule
            .add_system_to_set(Phase::PreRender, "CollectDrawLists", collect_draw_lists);
        app.schedule.add_exclusive_system_to_set(
            Phase::PreRender,
            "UploadInstanceTable",
            acacia_render3d::upload_instance_table,
        );
        app.schedule
            .add_system_to_set(Phase::PreRender, "SyncMaterialAssets", sync_referenced_material_assets);
        app.schedule.add_exclusive_system_to_set(
            Phase::PreRender,
            "PrepareAuthoredMaterials",
            prepare_authored_material_gpu,
        );
        // Material overrides are judged against the layouts of the materials
        // this frame holds, and drawn from bind groups of their own.
        app.schedule
            .add_system_to_set(Phase::PreRender, "PublishMaterialLayouts", publish_material_layouts);
        app.schedule
            .configure_set_order(Phase::PreRender, "SyncMaterialAssets", "PublishMaterialLayouts");
        app.schedule
            .configure_set_order(Phase::PreRender, "PublishMaterialLayouts", "BindMaterialOverrides");
        app.schedule
            .add_exclusive_system_to_set(Phase::PreRender, "PrepareObjectMaterials", prepare_object_materials);
        app.schedule
            .configure_set_order(Phase::PreRender, "SyncInstanceTable", "PrepareObjectMaterials");
        app.schedule
            .configure_set_order(Phase::PreRender, "BindMaterialOverrides", "PrepareObjectMaterials");
        app.schedule
            .configure_set_order(Phase::PreRender, "PrepareAuthoredMaterials", "PrepareObjectMaterials");
        app.schedule
            .configure_set_order(Phase::PreRender, "PrepareObjectMaterials", "CollectDrawLists");
        app.schedule
            .add_system_to_set(Phase::PreRender, "PrepareShadows", prepare_shadows);
        // Build the unified main-view opaque GPU batches from the collected draw
        // lists, pool geometry, and visibility bitset before the Render phase.
        app.schedule
            .add_exclusive_system_to_set(Phase::PreRender, "BuildOpaqueBatches", build_opaque_batches);

        // Create/resize the scene-color snapshot pyramid for the forward
        // transmissive pass, after CollectDrawLists: it only allocates the
        // pyramid when this frame's lists have transmissive draws.
        app.schedule
            .add_exclusive_system_to_set(Phase::PreRender, "PrepareSceneColor", prepare_scene_color_target);
        app.schedule
            .configure_set_order(Phase::PreRender, "CollectDrawLists", "PrepareSceneColor");

        // Render each Camera3D, with the frame steps its outputs read, in the
        // one frame loop of the Render phase.
        crate::systems::register_camera_3d_frame(&mut app.world);
        app.schedule
            .add_exclusive_system(Phase::Render, acacia_render::render_pipeline_system);
        // Each output a Camera3D draws uploads the camera's uniforms once the
        // driver has resolved its view against the view's history.
        let mut preparers = app.world.remove_resource::<RenderOutputPreparers>().unwrap_or_default();
        preparers.register(&[], upload_output_camera_uniforms);
        preparers.register(&["acacia::ssr"], acacia_post::ssr_temporal::prepare_ssr_output);
        app.world.insert_resource(preparers);

        // The instance table's buffer exists before the first upload writes
        // into it, and every draw list reads the slots the sync assigned.
        app.schedule
            .add_system_to_set(Phase::PreRender, "PrepareInstanceTable", prepare_instance_table);
        app.schedule
            .configure_set_order(Phase::PreRender, "RetargetMaterialPipelines", "PrepareInstanceTable");
        app.schedule
            .configure_set_order(Phase::PreRender, "PrepareInstanceTable", "UploadStaticInstances");
        app.schedule
            .configure_set_order(Phase::PreRender, "UploadStaticInstances", "CollectDrawLists");

        // Once the frame is submitted, read back the luminance the meter
        // measured and adapt each Automatic camera towards it.
        app.schedule.add_frame_end_system(read_back_view_luminance);
        app.schedule.add_frame_end_system(adapt_camera_exposure);

        // Ordering: FrustumCull -> PrepareCameraUniforms -> InvalidateMeshGpuCache -> CollectDrawLists -> PrepareShadows
        app.schedule
            .configure_set_order(Phase::PreRender, "RetargetMaterialPipelines", "PrepareCameraUniforms");
        app.schedule
            .configure_set_order(Phase::PreRender, "FrustumCull", "PrepareCameraUniforms");
        app.schedule
            .configure_set_order(Phase::PreRender, "PrepareCameraUniforms", "InvalidateMeshGpuCache");
        app.schedule
            .configure_set_order(Phase::PreRender, "InvalidateMeshGpuCache", "SyncMaterialAssets");
        app.schedule
            .configure_set_order(Phase::PreRender, "SyncMaterialAssets", "PrepareAuthoredMaterials");
        app.schedule
            .configure_set_order(Phase::PreRender, "PrepareAuthoredMaterials", "CollectDrawLists");
        app.schedule
            .configure_set_order(Phase::PreRender, "CollectDrawLists", "UploadInstanceTable");
        app.schedule
            .configure_set_order(Phase::PreRender, "UploadInstanceTable", "PrepareShadows");
        app.schedule
            .configure_set_order(Phase::PreRender, "UploadInstanceTable", "BuildOpaqueBatches");
        app.schedule
            .configure_set_order(Phase::PreRender, "PrepareShadows", "BuildOpaqueBatches");
        app.schedule
            .configure_set_order(Phase::PreRender, "PrepareBakedIndirect", "BuildOpaqueBatches");
    }
}

impl UnlitPlugin {
    /// Create GPU pipeline resources when a GpuDevice is available, for the
    /// world's shadow configuration and target settings. When no GpuDevice
    /// is present (e.g. headless tests), only a default DrawLists is
    /// inserted.
    pub(crate) fn init_gpu(world: &mut World) {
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

        let init =
            init.unwrap_or_else(|error| panic!("material GPU initialization rejected baked shader packages: {error}"));
        let skinned_deformer = skinned_deformer
            .unwrap_or_else(|error| panic!("skinned mesh GPU initialization rejected baked shader packages: {error}"));
        let mut skinned_store = world.remove_resource::<SkinnedMeshGpuStore>().unwrap_or_default();
        skinned_store.install_deformer(skinned_deformer);
        world.insert_resource(skinned_store);
        let default_materials = DefaultMaterialBindGroups {
            empty: init.empty_bg,
            unlit: init.default_material_bg,
            lit: init.default_lit_material_bg,
            pbr: init.default_pbr_material_bg,
            stylized: init.default_stylized_material_bg,
            camera_layout: init.camera_ub.layout,
            media_camera_layout: init.unlit_pipeline.media_camera_bg_layout,
            empty_layout: init.empty_bg_layout,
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
