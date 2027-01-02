use super::*;
use acacia_render::RenderPassEvent;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};

/// A stand-in for the built-in feature `id`, drawing at its event and order.
/// The UI overlay stands for one drawn on the frame.
struct TestFeature {
    id: &'static str,
}

impl AcaciaRenderFeature for TestFeature {
    fn id(&self) -> &'static str {
        self.id
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(self.place().0)
    }

    fn order(&self) -> i32 {
        self.place().1
    }

    fn name(&self) -> &str {
        self.id
    }

    fn add_passes(&self, _graph: &mut acacia_render::RenderGraph, _ctx: &acacia_render::RenderGraphContext<'_>) {}
}

impl acacia_render::engine::NativeRenderFeature for TestFeature {}

impl TestFeature {
    fn place(&self) -> (RenderPassEvent, i32) {
        match self.id {
            "acacia::opaque" => (RenderPassEvent::Opaques, 0),
            "acacia::ssr" => (RenderPassEvent::AfterGBuffer, 400),
            "acacia::transparent" => (RenderPassEvent::Transparents, 300),
            "acacia::bloom" => (RenderPassEvent::PostProcessing, 200),
            "acacia::tonemap" => (RenderPassEvent::PostProcessing, 500),
            "acacia::light2d::shadow" => (RenderPassEvent::AfterPostProcessing, 0),
            "acacia::light2d" => (RenderPassEvent::AfterPostProcessing, 100),
            "acacia::ui_overlay" => (RenderPassEvent::AfterRendering, 200),
            "acacia::composite" => (RenderPassEvent::Composite, 0),
            other => panic!("no stand-in for {other}"),
        }
    }
}

#[test]
fn plugin_no_op_without_render_pipeline() {
    let mut app = App::new();
    app.add_plugin(RenderPlugin2D);
}

#[test]
fn plugin_registers_feature_when_pipeline_present() {
    let mut app = App::new();
    app.add_resource(AcaciaRenderer::new());
    app.add_plugin(RenderPlugin2D);
    let pipeline = app.world.get_resource::<AcaciaRenderer>().unwrap();
    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|i| i.id).collect();
    assert!(
        ids.contains(&"acacia::sprites"),
        "RenderPlugin2D failed to register acacia::sprites into AcaciaRenderer; \
         features: {ids:?}"
    );
    assert_eq!(pipeline.feature_count(), 1);
}

#[test]
fn prep_plugin_does_not_register_feature() {
    let mut app = App::new();
    app.add_resource(AcaciaRenderer::new());
    app.add_plugin(SpriteRenderPrepPlugin);
    let pipeline = app.world.get_resource::<AcaciaRenderer>().unwrap();
    assert_eq!(pipeline.feature_count(), 0);
}

/// A 3D camera's sprites draw among its meshes, so the post effects and the
/// tone map treat them as they treat the meshes. A `Camera2D`'s layer draws
/// over the tone-mapped image.
#[test]
fn a_3d_chain_draws_world_sprites_into_hdr_and_the_camera2d_layer_on_ldr() {
    let mut pipeline = AcaciaRenderer::new();
    for id in [
        "acacia::opaque",
        "acacia::transparent",
        "acacia::ssr",
        "acacia::bloom",
        "acacia::tonemap",
        "acacia::composite",
        "acacia::ui_overlay",
    ] {
        pipeline.add_feature(Box::new(TestFeature { id }));
    }

    insert_sprites_features(&mut pipeline, false);

    let info = pipeline.feature_info();
    let ids: Vec<&'static str> = info.iter().map(|feature| feature.id).collect();
    assert_eq!(
        ids,
        vec![
            "acacia::ssr",
            "acacia::opaque",
            "acacia::transparent",
            "acacia::world_sprites",
            "acacia::bloom",
            "acacia::tonemap",
            "acacia::sprites",
            "acacia::composite",
            "acacia::ui_overlay"
        ]
    );
    let produces = |id: &str| {
        info.iter()
            .find(|feature| feature.id == id)
            .map(|feature| feature.produces.clone())
            .unwrap_or_default()
    };
    assert_eq!(
        produces("acacia::world_sprites"),
        vec![PipelineSlot::Color("hdr".to_string())]
    );
    assert!(produces("acacia::sprites").contains(&PipelineSlot::Color("ldr".to_string())));
}

/// A 3D camera's renderer may draw sprites and no mesh. The 2D layer added to
/// it draws only a `Camera2D`'s view, never the 3D camera's sprites again.
#[test]
fn a_3d_chain_of_world_sprites_alone_gets_the_camera2d_layer() {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(AcaciaWorldSpritesFeature));
    for id in ["acacia::tonemap", "acacia::composite"] {
        pipeline.add_feature(Box::new(TestFeature { id }));
    }

    ensure_sprites_features(&mut pipeline);
    let inserted = sprites_target(&pipeline);
    ensure_sprites_features(&mut pipeline);

    let ldr = PipelineSlot::Color("ldr".to_string());
    assert_eq!(inserted, ldr, "the inserted layer draws over the tone-mapped image");
    assert_eq!(sprites_target(&pipeline), ldr, "reconciling keeps it there");
}

fn sprites_target(pipeline: &AcaciaRenderer) -> PipelineSlot {
    let sprites = pipeline
        .feature_info()
        .into_iter()
        .find(|feature| feature.id == "acacia::sprites")
        .expect("sprite feature should be registered");
    sprites.produces[0].clone()
}

#[test]
fn plugin_targets_sprite_color_when_light2d_active() {
    let mut pipeline = AcaciaRenderer::new();

    insert_sprites_features(&mut pipeline, true);

    let sprite = pipeline
        .feature_info()
        .into_iter()
        .find(|feature| feature.id == "acacia::sprites")
        .expect("sprite feature should be registered");
    assert!(
        sprite
            .produces
            .contains(&PipelineSlot::Color("sprite_color".to_string()))
    );
}

#[test]
fn plugin_inserts_before_light2d_when_lighting_feature_present() {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::light2d::shadow",
    }));
    pipeline.add_feature(Box::new(TestFeature { id: "acacia::light2d" }));

    insert_sprites_features(&mut pipeline, true);

    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|i| i.id).collect();
    assert_eq!(
        ids,
        vec!["acacia::light2d::shadow", "acacia::sprites", "acacia::light2d"]
    );
}

#[test]
fn constructs_world_sprites_feature_from_empty_settings() {
    use acacia_render::CameraSourceKind;

    let mut registry = RenderFeatureConstructorRegistry::new();
    register_authored_feature_constructors(&mut registry);
    let feature = registry
        .construct(
            "acacia::world_sprites",
            &acacia_binary::Table::new(),
            CameraSourceKind::Camera3D,
        )
        .expect("world sprites construct from empty settings");
    assert_eq!(feature.id(), "acacia::world_sprites");
    assert_eq!(feature.name(), "World Sprites");
    assert!(
        registry
            .construct(
                "acacia::world_sprites",
                &acacia_binary::Table::new(),
                CameraSourceKind::Camera2D,
            )
            .is_err()
    );
}

#[test]
fn registers_the_sprite_features_and_the_2d_renderer_settings() {
    use acacia_render::CameraSourceKind;

    let mut registry = RenderFeatureConstructorRegistry::new();
    register_authored_feature_constructors(&mut registry);
    let described: Vec<_> = registry
        .descriptors()
        .iter()
        .map(|descriptor| (descriptor.id(), descriptor.asset_type(), descriptor.kinds().to_vec()))
        .collect();
    assert_eq!(
        described,
        [
            (
                "acacia::sprites",
                "acacia.render2d.spritesfeature",
                vec![CameraSourceKind::Camera2D]
            ),
            (
                "acacia::world_sprites",
                "acacia.render2d.worldspritesfeature",
                vec![CameraSourceKind::Camera3D]
            ),
        ]
    );
    let renderer = registry
        .renderer_settings(CameraSourceKind::Camera2D)
        .expect("a 2D renderer has settings");
    assert_eq!(renderer.fields.len(), 4);
    assert_eq!(renderer.fields[0].name, "isometric_angle");
    assert_eq!(renderer.fields[1].name, "pixels_per_unit");
    assert_eq!(renderer.fields[2].name, "pixel_snap_mode");
    assert_eq!(renderer.fields[3].name, "upscale_filter");
    assert!(registry.renderer_settings(CameraSourceKind::Camera3D).is_none());
}

#[test]
fn authored_2d_renderer_compiles_pixel_snap_mode_and_upscale_filter_settings() {
    use acacia_binary::{Table, Value};

    let mut registry = RenderFeatureConstructorRegistry::new();
    register_authored_feature_constructors(&mut registry);
    let table = Table::from([
        ("type".to_owned(), Value::String("acacia.render.renderer2d".to_owned())),
        ("pixel_snap_mode".to_owned(), Value::Integer(2)),
        ("upscale_filter".to_owned(), Value::Integer(1)),
    ]);
    let config = acacia_render::config::compile_authored_renderer(&table, &registry, |_| unreachable!())
        .expect("AcaciaRenderer2DAsset must accept pixel_snap_mode and upscale_filter");
    assert_eq!(config.settings.get("pixel_snap_mode"), Some(&Value::Integer(2)));
    assert_eq!(config.settings.get("upscale_filter"), Some(&Value::Integer(1)));
}

#[test]
fn constructs_sprites_feature_from_empty_settings() {
    use acacia_render::CameraSourceKind;

    let mut registry = RenderFeatureConstructorRegistry::new();
    register_authored_feature_constructors(&mut registry);
    let feature = registry
        .construct(
            "acacia::sprites",
            &acacia_binary::Table::new(),
            CameraSourceKind::Camera3D,
        )
        .expect("sprites constructs from empty settings");
    assert_eq!(feature.id(), "acacia::sprites");
}

#[test]
fn each_camera2d_jobs_plugin_registers_the_camera2d_cameras() {
    use acacia_render::{CameraRenderers, CameraSourceKind};

    for interleaved in [false, true] {
        let mut app = App::new();
        if interleaved {
            app.add_plugin(InterleavedCamera2DPlugin);
        } else {
            app.add_plugin(Camera2DJobsPlugin);
        }
        let renderers = app.world.resource::<CameraRenderers>();
        assert!(
            renderers.kind_cameras(CameraSourceKind::Camera2D).is_some(),
            "interleaved {interleaved}"
        );
        assert_eq!(
            renderers.kind_renderer(CameraSourceKind::Camera2D).is_some(),
            interleaved,
            "only a composition with Camera3D draws its Camera2D jobs through a chain of their own"
        );
    }
}

/// The live pipeline of a mixed build ends in the 3D post chain, which would
/// overwrite what earlier cameras drew, so a Camera2D job paints the frame.
#[test]
fn the_interleaved_plugin_draws_camera2d_jobs_straight_into_the_frame() {
    use acacia_render::{CameraRenderers, CameraSourceKind, FRAME_TARGET_GRAPH_OUTPUT};

    let mut app = App::new();
    let mut pipeline = AcaciaRenderer::new();
    for id in ["acacia::opaque", "acacia::tonemap", "acacia::composite"] {
        pipeline.add_feature(Box::new(TestFeature { id }));
    }
    app.add_resource(pipeline);
    app.add_plugin(InterleavedCamera2DPlugin);

    let renderers = app.world.resource::<CameraRenderers>();
    let info = renderers
        .kind_renderer(CameraSourceKind::Camera2D)
        .expect("a Camera2D chain")
        .feature_info();
    let ids: Vec<&'static str> = info.iter().map(|feature| feature.id).collect();
    assert_eq!(ids, vec!["acacia::sprites"]);
    assert!(
        info[0]
            .produces
            .contains(&PipelineSlot::Color(FRAME_TARGET_GRAPH_OUTPUT.to_string()))
    );
}

#[cfg(feature = "lighting-2d")]
#[test]
fn a_lit_camera2d_chain_lights_its_sprites_into_the_frame() {
    use acacia_render::{CameraRenderers, CameraSourceKind, FRAME_TARGET_GRAPH_OUTPUT};

    let mut app = App::new();
    app.add_resource(acacia_light2d::LightActive2D);
    app.add_plugin(InterleavedCamera2DPlugin);

    let renderers = app.world.resource::<CameraRenderers>();
    let info = renderers
        .kind_renderer(CameraSourceKind::Camera2D)
        .expect("a Camera2D chain")
        .feature_info();
    let ids: Vec<&'static str> = info.iter().map(|feature| feature.id).collect();
    assert_eq!(ids, vec!["acacia::sprites", "acacia::light2d"]);
    assert!(
        info[0]
            .produces
            .contains(&PipelineSlot::Color(SPRITE_COLOR_TARGET.to_string()))
    );
    assert!(
        info[0]
            .produces
            .contains(&PipelineSlot::Color(acacia_light2d::SHADOW_MAP_2D_NAME.into()))
    );
    assert_eq!(
        info[1].produces,
        vec![PipelineSlot::Color(FRAME_TARGET_GRAPH_OUTPUT.to_string())]
    );
    let pipeline = renderers.kind_renderer(CameraSourceKind::Camera2D).unwrap();
    assert!(pipeline.validate().is_ok());
    let mut graph = acacia_render::engine::RhiRenderGraph::new(64, 64);
    pipeline.build_graph(&mut graph, &app.world);
    graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);
    let compiled = graph.compile().expect("the lit sprite output consumes its shadow map");
    let passes = acacia_render::debug::compiled_pass_names(&graph, &compiled);
    assert_eq!(passes, ["shadow2d", "sprites", "light2d"]);
}

#[test]
fn assembling_a_2d_default_applies_its_sort_settings_through_the_camera2d_settings_hook() {
    use acacia_binary::{Table, Value};
    let mut app = App::new();
    app.add_resource(AcaciaRenderer::new());
    app.add_plugin(RenderPlugin2D);
    let mut renderer = Table::new();
    renderer.insert("type".to_owned(), Value::String("acacia.render.renderer2d".to_owned()));
    renderer.insert(
        "settings".to_owned(),
        Value::Table(Table::from([("isometric_angle".to_owned(), Value::Float(30.0))])),
    );
    let id = acacia_core::AssetId::from_stable_name("isometric-2d");
    let manifest = acacia_loader::RendererManifest {
        renderers: vec![acacia_loader::BakedRenderer {
            id,
            pipeline: acacia_binary::binary_value::encode(&Value::Table(renderer)).unwrap(),
        }],
        defaults: vec![id],
        quality_levels: Vec::new(),
    };

    acacia_render::config::assemble_renderers(&mut app.world, &manifest).unwrap();

    let axis = app.world.resource::<crate::IsometricProjection>().axis;
    assert_eq!(axis, crate::IsometricProjection::from_angle_degrees(30.0).axis);
}

#[test]
fn only_the_active_quality_levels_default_2d_renderer_applies_pixel_perfect_defaults() {
    use crate::camera2d::{PixelPerfectDefaults, PixelSnapMode, PixelUpscaleFilter};
    use acacia_binary::{Table, Value};

    let baked_2d = |name: &str, ppu: f64, snap: i64, filter: i64| {
        let mut renderer = Table::new();
        renderer.insert("type".to_owned(), Value::String("acacia.render.renderer2d".to_owned()));
        renderer.insert(
            "settings".to_owned(),
            Value::Table(Table::from([
                ("pixels_per_unit".to_owned(), Value::Float(ppu)),
                ("pixel_snap_mode".to_owned(), Value::Integer(snap)),
                ("upscale_filter".to_owned(), Value::Integer(filter)),
            ])),
        );
        acacia_loader::BakedRenderer {
            id: acacia_core::AssetId::from_stable_name(name),
            pipeline: acacia_binary::binary_value::encode(&Value::Table(renderer)).unwrap(),
        }
    };

    let mut app = App::new();
    app.add_resource(AcaciaRenderer::new());
    app.add_plugin(crate::SpritePlugin);
    app.add_plugin(RenderPlugin2D);

    let default_2d = baked_2d("pixel-default-2d", 16.0, 2, 1);
    let secondary_2d = baked_2d("pixel-secondary-2d", 32.0, 1, 2);

    // Even when a camera explicitly selects secondary_2d, project defaults come
    // from the active quality level's default 2D renderer — matching PixelsPerUnit.
    let cam = app.world.spawn();
    app.world.add_component(
        cam,
        crate::Camera2D::default().with_renderer(acacia_core::AssetRef::new(secondary_2d.id)),
    );

    let manifest = acacia_loader::RendererManifest {
        renderers: vec![default_2d.clone(), secondary_2d.clone()],
        defaults: vec![default_2d.id],
        quality_levels: vec![
            acacia_loader::BakedQualityLevel {
                defaults: vec![secondary_2d.id],
                substitutions: Vec::new(),
            },
            acacia_loader::BakedQualityLevel::default(),
        ],
    };

    acacia_render::config::assemble_renderers(&mut app.world, &manifest).unwrap();
    assert_eq!(
        *app.world.resource::<crate::PixelsPerUnit>(),
        crate::PixelsPerUnit::new(16.0)
    );
    assert_eq!(
        *app.world.resource::<PixelPerfectDefaults>(),
        PixelPerfectDefaults {
            pixel_snap_mode: PixelSnapMode::Vertex,
            upscale_filter: PixelUpscaleFilter::SharpBilinear,
        }
    );

    // Switching the active quality level switches the default 2D renderer and applies its defaults.
    app.world
        .resource_mut::<acacia_render::CameraRenderers>()
        .set_quality_level(Some(0))
        .expect("quality level 0 exists");
    acacia_render::config::assemble_renderers(&mut app.world, &manifest).unwrap();
    assert_eq!(
        *app.world.resource::<crate::PixelsPerUnit>(),
        crate::PixelsPerUnit::new(32.0)
    );
    assert_eq!(
        *app.world.resource::<PixelPerfectDefaults>(),
        PixelPerfectDefaults {
            pixel_snap_mode: PixelSnapMode::Transform,
            upscale_filter: PixelUpscaleFilter::Linear,
        }
    );
}

fn feature_signature(pipeline: &AcaciaRenderer) -> Vec<(&'static str, bool, Vec<PipelineSlot>)> {
    pipeline
        .feature_info()
        .into_iter()
        .map(|feature| (feature.id, feature.enabled, feature.produces))
        .collect()
}

#[test]
fn assembly_reconciles_2d_post_target_when_render2d_registers_before_post() {
    let build = |render2d_first: bool| {
        let mut app = App::new();
        app.add_resource(AcaciaRenderer::new());
        if render2d_first {
            app.add_plugin(RenderPlugin2D);
            let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
            pipeline.add_feature(Box::new(TestFeature { id: "acacia::tonemap" }));
            pipeline.add_feature(Box::new(TestFeature {
                id: "acacia::composite",
            }));
        } else {
            let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
            pipeline.add_feature(Box::new(TestFeature { id: "acacia::tonemap" }));
            pipeline.add_feature(Box::new(TestFeature {
                id: "acacia::composite",
            }));
            app.add_plugin(RenderPlugin2D);
        }
        acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();
        app
    };

    let render2d_first = build(true);
    let post_first = build(false);

    let sig_first = feature_signature(&render2d_first.world.resource::<AcaciaRenderer>());
    let sig_second = feature_signature(&post_first.world.resource::<AcaciaRenderer>());
    assert_eq!(sig_first, sig_second);
    let ids: Vec<&'static str> = sig_first.iter().map(|(id, _, _)| *id).collect();
    assert_eq!(ids, vec!["acacia::sprites", "acacia::tonemap", "acacia::composite"]);
    assert!(sig_first[0].2.contains(&PipelineSlot::Color("hdr".to_owned())));
}

#[test]
fn assembly_reconciles_3d_world_sprites_and_ldr_layer_when_render2d_registers_before_3d() {
    let build = |render2d_first: bool| {
        let mut app = App::new();
        app.add_resource(AcaciaRenderer::new());
        let add_3d = |app: &mut App| {
            let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
            for id in [
                "acacia::opaque",
                "acacia::transparent",
                "acacia::tonemap",
                "acacia::composite",
            ] {
                pipeline.add_feature(Box::new(TestFeature { id }));
            }
        };
        if render2d_first {
            app.add_plugin(RenderPlugin2D);
            add_3d(&mut app);
        } else {
            add_3d(&mut app);
            app.add_plugin(RenderPlugin2D);
        }
        acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();
        app
    };

    let render2d_first = build(true);
    let three_d_first = build(false);

    let sig_first = feature_signature(&render2d_first.world.resource::<AcaciaRenderer>());
    let sig_second = feature_signature(&three_d_first.world.resource::<AcaciaRenderer>());
    assert_eq!(sig_first, sig_second);
    let ids: Vec<&'static str> = sig_first.iter().map(|(id, _, _)| *id).collect();
    assert_eq!(
        ids,
        vec![
            "acacia::opaque",
            "acacia::transparent",
            "acacia::world_sprites",
            "acacia::tonemap",
            "acacia::sprites",
            "acacia::composite",
        ]
    );
    let sprites = sig_first.iter().find(|(id, _, _)| *id == "acacia::sprites").unwrap();
    assert!(sprites.2.contains(&PipelineSlot::Color("ldr".to_owned())));
}

#[cfg(feature = "lighting-2d")]
#[test]
fn assembly_reconciles_render2d_and_light2d_in_live_and_camera2d_renderers_in_any_order() {
    let build = |reversed: bool| {
        let mut app = App::new();
        app.add_resource(AcaciaRenderer::new());
        let add_3d = |app: &mut App| {
            let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
            for id in ["acacia::opaque", "acacia::tonemap", "acacia::composite"] {
                pipeline.add_feature(Box::new(TestFeature { id }));
            }
        };
        if reversed {
            app.add_plugin(RenderPlugin2D);
            app.add_plugin(InterleavedCamera2DPlugin);
            app.add_plugin(acacia_light2d::LightPlugin2D);
            add_3d(&mut app);
        } else {
            add_3d(&mut app);
            app.add_plugin(acacia_light2d::LightPlugin2D);
            app.add_plugin(RenderPlugin2D);
            app.add_plugin(InterleavedCamera2DPlugin);
        }
        acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();
        app
    };

    let standard = build(false);
    let reversed = build(true);

    let live_standard = standard.world.resource::<AcaciaRenderer>();
    let live_reversed = reversed.world.resource::<AcaciaRenderer>();
    assert_eq!(feature_signature(&live_standard), feature_signature(&live_reversed));
    assert!(live_reversed.validate().is_ok());

    let standard_renderers = standard.world.resource::<CameraRenderers>();
    let kind_standard = standard_renderers.kind_renderer(CameraSourceKind::Camera2D).unwrap();
    let reversed_renderers = reversed.world.resource::<CameraRenderers>();
    let kind_reversed = reversed_renderers.kind_renderer(CameraSourceKind::Camera2D).unwrap();
    assert_eq!(feature_signature(kind_standard), feature_signature(kind_reversed));
    assert!(kind_reversed.validate().is_ok());

    let live_ids: Vec<&'static str> = live_reversed.feature_info().iter().map(|f| f.id).collect();
    assert_eq!(
        live_ids,
        vec![
            "acacia::opaque",
            "acacia::world_sprites",
            "acacia::tonemap",
            "acacia::sprites",
            "acacia::light2d",
            "acacia::composite",
        ]
    );
    let live_light = live_reversed
        .feature_info()
        .into_iter()
        .find(|f| f.id == "acacia::light2d")
        .unwrap();
    assert_eq!(live_light.produces, vec![PipelineSlot::Color("ldr".to_owned())]);

    let kind_ids: Vec<&'static str> = kind_reversed.feature_info().iter().map(|f| f.id).collect();
    assert_eq!(kind_ids, vec!["acacia::sprites", "acacia::light2d"]);
    let kind_sprites = kind_reversed
        .feature_info()
        .into_iter()
        .find(|f| f.id == "acacia::sprites")
        .unwrap();
    assert!(
        kind_sprites
            .produces
            .contains(&PipelineSlot::Color(SPRITE_COLOR_TARGET.to_owned()))
    );
}
