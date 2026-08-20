use acacia_app::{App, Plugin};
use acacia_ecs::{Phase, World};
use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice, SamplerCache, TextureStore};
use acacia_light3d::shadow::{ShadowConfig, ShadowState};
use acacia_loader::AssetServer;
use acacia_post::{CompositeFeature, TonemapFeature};
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render::{
    ImmediateDepthFeature, ImmediateOverlayFeature, RenderPipeline, RenderTargetSettings,
};
use acacia_render3d::{
    invalidate_mesh_gpu_cache_system, IndirectDrawBuffer, InstanceBuffer, MeshGpuStore,
    VisibilityBitset3D,
};
use acacia_shader::ShaderVariantCache;

use crate::draw::{
    DefaultMaterialBindGroups, DrawLists, MaterialBindGroupStore, ModelBindGroupStore,
};
use crate::features::{OpaqueUnlitFeature, TransparentFeature};
use crate::gpu_driven_unlit::{
    build_gpu_driven_unlit_batches, GpuDrivenUnlitConfig, UnlitGpuCullFeature,
};
use crate::instance_gpu_buffer::prepare_instance_buffer;
use crate::loader::{MaterialLoader, PbrMaterialLoader, StylizedMaterialLoader};
use crate::material::MaterialStore;
use crate::pbr_features::{
    DeferredLightingFeature, ForwardOpaquePbrFeature, ForwardTransmissiveFeature, GBufferFeature,
};
use crate::scene_color::{prepare_scene_color_target, SceneColorCopyFeature};
use crate::shadow_feature::{prepare_shadows, ShadowFeature};
use crate::skybox_feature::SkyboxFeature;
use crate::systems::{
    collect_draw_lists, prepare_camera_uniforms, render3d_pipeline_system,
    sync_referenced_material_assets,
};

/// Unlit rendering plugin. Registers all shared rendering infrastructure
/// and the unlit forward pass + tonemap + composite features.
pub struct UnlitPlugin;

impl Plugin for UnlitPlugin {
    fn build(&self, app: &mut App) {
        // Register shared resources (infrastructure from 6g)
        app.add_resource(MaterialStore::new());
        app.add_resource(MeshGpuStore::new());
        app.add_resource(ModelBindGroupStore::new());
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
        }

        // GPU pipeline resources: create CameraUniformBuffer, pipeline
        // resources, default materials, etc. when a GpuDevice is available.
        // Falls back to a default DrawLists when no GPU is present.
        Self::try_init_gpu(&mut app.world);

        // Add features to the render pipeline
        let pipeline = app.world.resource_mut::<RenderPipeline>();
        pipeline.add_feature(Box::new(ShadowFeature));
        pipeline.add_feature(Box::new(GBufferFeature));
        pipeline.add_feature(Box::new(DeferredLightingFeature));
        // Frustum-only multi-batch GPU cull for the unlit forward pass. Adds the
        // `gpu_cull` passes only when `BuildGpuDrivenUnlitBatches` published an
        // `UnlitGpuDrivenState` this frame; otherwise it adds nothing and the
        // graph is byte-identical to the legacy pipeline. Must precede
        // `OpaqueUnlitFeature` so its `instance_data`/`visible_instances`/
        // `indirect_args` outputs are available to the GPU-driven draw branch.
        pipeline.add_feature(Box::new(UnlitGpuCullFeature));
        pipeline.add_feature(Box::new(OpaqueUnlitFeature));
        // Forward-extended opaque PBR pass. Registered after deferred lighting
        // and the opaque forward pass so its lobe shading composites over the
        // deferred `hdr` result, and before the skybox / transparent passes so
        // its depth-written geometry occludes them. Materials without extension
        // lobes never route here, so a scene with none produces a byte-identical
        // graph (the pass runs empty and returns immediately).
        pipeline.add_feature(Box::new(ForwardOpaquePbrFeature));
        pipeline.add_feature(Box::new(SkyboxFeature));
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
        pipeline.add_feature(Box::new(ImmediateDepthFeature));
        pipeline.add_feature(Box::new(TonemapFeature::new()));
        pipeline.add_feature(Box::new(CompositeFeature));
        pipeline.add_feature(Box::new(ImmediateOverlayFeature));

        // Register PreRender systems (ordered after FrustumCull from RenderPlugin3D)
        app.schedule.add_system_to_set(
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
        app.schedule
            .add_system_to_set(Phase::PreRender, "PrepareShadows", prepare_shadows);
        // GPU upload of the InstanceBuffer happens here. The CPU buffer is
        // populated by `extract_instance_buffer_system` (registered by
        // RenderPlugin3D) earlier in PreRender; this system mirrors it to
        // the GPU `InstanceGpuBuffer` so render passes can bind it at group 4.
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

        // Ordering: FrustumCull -> PrepareCameraUniforms -> InvalidateMeshGpuCache -> CollectDrawLists -> PrepareShadows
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
            "CollectDrawLists",
        );
        app.schedule
            .configure_set_order(Phase::PreRender, "CollectDrawLists", "PrepareShadows");
        // ExtractInstanceBuffer runs in RenderPlugin3D's PreRender wave;
        // PrepareInstanceBuffer must observe its CPU-side output before any
        // render pass executes.
        app.schedule.configure_set_order(
            Phase::PreRender,
            "ExtractInstanceBuffer",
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

        // Re-insert GPU stores
        world.insert_resource(gpu);
        world.insert_resource(buffers);
        world.insert_resource(textures);
        world.insert_resource(bind_groups);
        world.insert_resource(samplers);

        let init = init.unwrap_or_else(|error| {
            panic!("material GPU initialization rejected baked shader packages: {error}")
        });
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
        world.insert_resource(init.camera_ub);
        world.insert_resource(init.unlit_pipeline);
        world.insert_resource(init.lit_pipeline);
        world.insert_resource(init.draw_lists);
        world.insert_resource(init.light_buffer);
        world.insert_resource(init.instance_gpu_buffer);
        world.insert_resource(init.pbr_pipeline);
        world.insert_resource(init.stylized_pipeline);
        world.insert_resource(init.deferred_lighting_pipeline);
        let shadow_uniform_handle = init.shadow_depth_pipeline.shadow_uniform_buffer;
        world.insert_resource(init.shadow_depth_pipeline);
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
mod tests {
    use super::*;
    use crate::LitPlugin;

    #[test]
    fn plugin_registers_resources_and_features() {
        let mut app = App::new();
        app.add_resource(RenderPipeline::new());
        app.add_plugin(UnlitPlugin);

        // Resources exist
        let _ = app.world.resource::<MaterialStore>();
        let _ = app.world.resource::<MeshGpuStore>();
        let _ = app.world.resource::<VisibilityBitset3D>();
        let _ = app.world.resource::<InstanceBuffer>();
        let _ = app.world.resource::<IndirectDrawBuffer>();
        let _ = app.world.resource::<DrawLists>();

        // Pipeline has 14 features (shadow_csm, gbuffer, deferred_lighting,
        // unlit_gpu_cull, opaque_unlit, forward_opaque_pbr, skybox,
        // scene_color_copy, forward_transmissive, transparent,
        // immediate_depth, tonemap, composite, immediate_overlay).
        let pipeline = app.world.resource::<RenderPipeline>();
        assert_eq!(pipeline.feature_count(), 14);
        assert!(pipeline.validate().is_ok());

        // The transparent forward pass must be registered (alpha-blend draws are
        // collected into `DrawLists::transparent` and would render nothing
        // without it) and must sit after the opaque/skybox passes but before
        // tonemap so blend geometry composites over the opaque scene in linear
        // HDR.
        let ids: Vec<&str> = pipeline.feature_info().iter().map(|info| info.id).collect();
        let pos = |id: &str| ids.iter().position(|candidate| *candidate == id);
        let opaque = pos("acacia::opaque_unlit").expect("opaque unlit pass registered");
        let skybox = pos("acacia::skybox").expect("skybox pass registered");
        let transparent = pos("acacia::transparent").expect("transparent pass registered");
        let immediate_depth =
            pos("acacia::immediate_depth").expect("immediate depth pass registered");
        let tonemap = pos("acacia::tonemap").expect("tonemap pass registered");
        let composite = pos("acacia::composite").expect("composite pass registered");
        let immediate_overlay =
            pos("acacia::immediate_overlay").expect("immediate overlay pass registered");
        assert!(
            opaque < transparent
                && skybox < transparent
                && transparent < immediate_depth
                && immediate_depth < tonemap
                && tonemap < composite
                && composite < immediate_overlay,
            "immediate passes must bracket tonemap/composite in the expected order; got {ids:?}"
        );

        // The scene-color snapshot must read hdr after the skybox (so glass
        // shows the sky) and the transmissive pass must sit between the
        // snapshot and the transparent pass.
        let snapshot = pos("acacia::scene_color_copy").expect("scene_color_copy registered");
        let transmissive =
            pos("acacia::forward_transmissive").expect("forward_transmissive registered");
        assert!(
            skybox < snapshot && snapshot < transmissive && transmissive < transparent,
            "snapshot/transmissive must register between skybox and transparent; got {ids:?}"
        );
    }

    #[test]
    fn render_plugins_update_without_gpu_resources() {
        let mut app = App::new();
        app.add_plugin(UnlitPlugin);
        app.add_plugin(LitPlugin);

        app.update();
    }

    #[test]
    fn unlit_plugin_tolerates_partial_gpu_resources() {
        let mut app = App::new();
        app.add_resource(RenderPipeline::new());
        app.add_resource(BufferStore::new());

        app.add_plugin(UnlitPlugin);
        app.update();

        let _ = app.world.resource::<DrawLists>();
    }
}
