use super::*;
use crate::LitPlugin;

/// The G-buffer, the depth-normal prepass and the decals draw with the
/// frame's sample count, so the device has to draw their formats with it.
#[test]
fn the_plugin_fits_the_sample_count_to_what_its_passes_attach() {
    let mut app = App::new();
    app.add_resource(AcaciaRenderer::new());
    app.add_plugin(UnlitPlugin);
    let registered = app.world.resource::<MultisampledTargetFormats>();
    let attached = GBUFFER_ATTACHMENTS
        .iter()
        .map(|attachment| attachment.format)
        .chain(DECAL_SCRATCH.map(|(_, format)| format));
    for format in attached {
        assert!(registered.formats().contains(&format), "{format:?}");
    }
    assert!(registered.formats().contains(&acacia_rhi::TextureFormat::Rgba16Uint));
}

#[test]
fn plugin_registers_resources_and_features() {
    let mut app = App::new();
    app.add_resource(AcaciaRenderer::new());
    app.add_plugin(UnlitPlugin);

    // Resources exist
    let _ = app.world.resource::<MaterialStore>();
    let _ = app.world.resource::<MeshGpuStore>();
    let _ = app.world.resource::<VisibilityBitset3D>();
    let _ = app.world.resource::<InstanceBuffer>();
    let _ = app.world.resource::<IndirectDrawBuffer>();
    let _ = app.world.resource::<DrawLists>();

    let pipeline = app.world.resource::<AcaciaRenderer>();
    assert!(pipeline.validate().is_ok());

    // The transparent forward pass must be registered (alpha-blend draws are
    // collected into `DrawLists::transparent` and would render nothing
    // without it) and must sit after the opaque/skybox passes but before
    // tonemap so blend geometry composites over the opaque scene in linear
    // HDR.
    let ids: Vec<&str> = pipeline.feature_info().iter().map(|info| info.id).collect();
    let pos = |id: &str| ids.iter().position(|candidate| *candidate == id);
    let deformation = pos("acacia::skinned_mesh_deform").expect("GPU deformation registered");
    let shadows = pos("acacia::shadow").expect("shadow pass registered");
    let clusters = pos("acacia::light_clusters").expect("light clusters registered");
    let gbuffer = pos("acacia::gbuffer").expect("gbuffer pass registered");
    let prepass = pos("acacia::depth_normal_prepass").expect("depth-normal prepass registered");
    let lighting = pos("acacia::deferred_lighting").expect("deferred lighting registered");
    let opaque = pos("acacia::opaque").expect("opaque unlit pass registered");
    let skybox = pos("acacia::sky").expect("skybox pass registered");
    let transparent = pos("acacia::transparent").expect("transparent pass registered");
    let history = pos("acacia::ssr_scene_history").expect("SSR scene history registered");
    let exposure = pos("acacia::exposure").expect("exposure meter registered");
    let immediate_depth = pos("acacia::immediate_depth").expect("immediate depth pass registered");
    let temporal = pos("acacia::temporal_anti_aliasing").expect("temporal resolve registered");
    let tonemap = pos("acacia::tonemap").expect("tonemap pass registered");
    let composite = pos("acacia::composite").expect("composite pass registered");
    let immediate_overlay = pos("acacia::immediate_overlay").expect("immediate overlay pass registered");
    assert!(
        deformation < shadows
            && shadows < clusters
            && clusters < gbuffer
            && gbuffer < prepass
            && prepass < lighting
            && opaque < transparent
            && skybox < transparent
            && transparent < history
            && history < exposure
            && exposure < immediate_depth
            && immediate_depth < temporal
            && temporal < tonemap
            && tonemap < composite
            && composite < immediate_overlay,
        "the meter must measure the scene before the immediate passes bracket \
         tonemap/composite; got {ids:?}"
    );

    // The scene-color snapshot must read hdr after the skybox (so glass
    // shows the sky) and the transmissive pass must sit between the
    // snapshot and the transparent pass.
    let snapshot = pos("acacia::scene_color_copy").expect("scene_color_copy registered");
    let transmissive = pos("acacia::forward_transmissive").expect("forward_transmissive registered");
    assert!(
        skybox < snapshot && snapshot < transmissive && transmissive < transparent,
        "snapshot/transmissive must register between skybox and transparent; got {ids:?}"
    );

    // The object motion follows every opaque pass, whose depth it tests
    // against, and precedes the sky, which draws no object.
    let forward_opaque = pos("acacia::forward_opaque_pbr").expect("forward opaque registered");
    let phase1_depth = pos("acacia::phase1_depth_copy").expect("phase-1 depth copy registered");
    let hiz_build = pos("acacia::hiz_build").expect("HiZ build registered");
    let gbuffer_phase2 = pos("acacia::gbuffer_phase2").expect("gbuffer phase 2 registered");
    let forward_hiz = pos("acacia::forward_hiz_build").expect("forward HiZ build registered");
    let motion = pos("acacia::object_motion").expect("object motion registered");
    assert!(
        gbuffer < phase1_depth && phase1_depth < hiz_build && hiz_build < gbuffer_phase2 && gbuffer_phase2 < lighting,
        "deferred split must bracket phase-1 depth copy and HiZ build before lighting; got {ids:?}"
    );
    assert!(
        opaque < forward_opaque && forward_opaque < forward_hiz && forward_hiz < motion && motion < skybox,
        "forward HiZ build must register between forward opaque passes and object motion; got {ids:?}"
    );
}

#[test]
fn plugin_shapes_deferred_split_and_forward_hiz_by_path() {
    use acacia_render::feature::RenderingPath;

    let mut app = App::new();
    app.add_resource(AcaciaRenderer::new());
    app.add_plugin(UnlitPlugin);
    app.add_plugin(crate::AdvancedRenderingPlugin::with_config(
        crate::AdvancedRenderingConfig {
            ssao: Some(acacia_post::SsaoConfig::default()),
            ..Default::default()
        },
    ));

    let drawn_ids = |app: &mut App, path: RenderingPath| -> Vec<&'static str> {
        let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
        pipeline.shape_for(Some(path));
        assert!(pipeline.validate().is_ok());
        pipeline
            .feature_info()
            .into_iter()
            .filter(|info| info.enabled)
            .map(|info| info.id)
            .collect()
    };

    let deferred = drawn_ids(&mut app, RenderingPath::Deferred);
    assert!(deferred.contains(&"acacia::phase1_depth_copy"), "{deferred:?}");
    assert!(deferred.contains(&"acacia::hiz_build"), "{deferred:?}");
    assert!(deferred.contains(&"acacia::gbuffer_phase2"), "{deferred:?}");
    assert!(deferred.contains(&"acacia::depth_copy"), "{deferred:?}");
    assert!(!deferred.contains(&"acacia::forward_hiz_build"), "{deferred:?}");

    for path in [RenderingPath::Forward, RenderingPath::ForwardPlus] {
        let ids = drawn_ids(&mut app, path);
        assert!(ids.contains(&"acacia::forward_hiz_build"), "{path:?}: {ids:?}");
        assert!(!ids.contains(&"acacia::phase1_depth_copy"), "{path:?}: {ids:?}");
        assert!(!ids.contains(&"acacia::hiz_build"), "{path:?}: {ids:?}");
        assert!(!ids.contains(&"acacia::gbuffer_phase2"), "{path:?}: {ids:?}");
    }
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
    app.add_resource(AcaciaRenderer::new());
    app.add_resource(BufferStore::new());

    app.add_plugin(UnlitPlugin);
    app.update();

    let _ = app.world.resource::<DrawLists>();
}

/// Profiles load through the plugin's asset server, and their table starts
/// empty for the shading to fill.
#[test]
fn the_plugin_loads_diffusion_profiles_and_holds_their_table() {
    let mut app = App::new();
    app.add_plugin(UnlitPlugin);
    assert!(app.world.resource::<DiffusionProfileTable>().is_empty());

    let value = toml::from_str::<acacia_binary::Value>("type = \"acacia.material.diffusionprofile\"\nior = 1.5\n")
        .expect("profile fixture parses");
    let bytes = acacia_binary::binary_value::encode(&value).unwrap();
    let profile = app
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<crate::DiffusionProfile>(acacia_core::AssetId::new(), &bytes);

    assert_eq!(profile.get().map(|profile| profile.ior), Some(1.5));
}

/// The scene color pyramid is made when this frame's draw lists have a
/// transmissive draw, so its system runs after the lists are collected however
/// late other orders push the collection.
#[test]
fn the_scene_color_target_is_prepared_after_the_draw_lists_are_collected() {
    #[derive(Default)]
    struct Order(Vec<&'static str>);
    impl acacia_ecs::Resource for Order {}

    let mut app = App::new();
    app.add_resource(Order::default());
    app.schedule
        .add_exclusive_system_to_set(Phase::PreRender, "ProbeAfterSceneColor", |world: &mut World| {
            world.resource_mut::<Order>().0.push("after scene color");
        });
    app.add_resource(AcaciaRenderer::new());
    app.add_plugin(UnlitPlugin);
    app.schedule
        .add_exclusive_system_to_set(Phase::PreRender, "ProbeBeforeCollect", |world: &mut World| {
            world.resource_mut::<Order>().0.push("before collect");
        });
    app.schedule
        .configure_set_order(Phase::PreRender, "ProbeBeforeCollect", "CollectDrawLists");
    app.schedule
        .configure_set_order(Phase::PreRender, "PrepareSceneColor", "ProbeAfterSceneColor");

    app.update();

    assert_eq!(app.world.resource::<Order>().0, ["before collect", "after scene color"]);
}
