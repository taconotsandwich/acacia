use super::*;
use acacia_ecs::World;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;

struct TestFeature {
    id: &'static str,
}

impl RenderFeature for TestFeature {
    fn id(&self) -> &'static str {
        self.id
    }

    fn name(&self) -> &str {
        self.id
    }

    fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
}

#[test]
fn plugin_no_op_without_render_pipeline() {
    let mut app = App::new();
    app.add_plugin(RenderPlugin2D);
}

#[test]
fn plugin_registers_feature_when_pipeline_present() {
    let mut app = App::new();
    app.add_resource(RenderPipeline::new());
    app.add_plugin(RenderPlugin2D);
    let pipeline = app.world.get_resource::<RenderPipeline>().unwrap();
    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|i| i.id).collect();
    assert!(
        ids.contains(&"acacia::sprites"),
        "RenderPlugin2D failed to register acacia::sprites into RenderPipeline; \
         features: {ids:?}"
    );
    assert_eq!(pipeline.feature_count(), 1);
}

#[test]
fn prep_plugin_does_not_register_feature() {
    let mut app = App::new();
    app.add_resource(RenderPipeline::new());
    app.add_plugin(SpriteRenderPrepPlugin);
    let pipeline = app.world.get_resource::<RenderPipeline>().unwrap();
    assert_eq!(pipeline.feature_count(), 0);
}

/// A 3D camera's sprites draw among its meshes, so the post effects and the
/// tone map treat them as they treat the meshes. A `Camera2D`'s layer draws
/// over the tone-mapped image.
#[test]
fn a_3d_chain_draws_world_sprites_into_hdr_and_the_camera2d_layer_on_ldr() {
    let mut pipeline = RenderPipeline::new();
    for id in [
        "acacia::opaque_unlit",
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
            "acacia::opaque_unlit",
            "acacia::transparent",
            "acacia::ssr",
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

#[test]
fn plugin_targets_sprite_color_when_light2d_active() {
    let mut pipeline = RenderPipeline::new();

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
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::light2d::shadow",
    }));
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::light2d",
    }));

    insert_sprites_features(&mut pipeline, true);

    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|i| i.id).collect();
    assert_eq!(
        ids,
        vec![
            "acacia::light2d::shadow",
            "acacia::sprites",
            "acacia::light2d"
        ]
    );
}

#[test]
fn constructs_world_sprites_feature_from_empty_settings() {
    use acacia_render::config::RendererContext;

    let mut registry = RenderFeatureConstructorRegistry::new();
    register_authored_feature_constructors(&mut registry);
    let feature = registry
        .construct(
            "acacia::world_sprites",
            &acacia_binary::Table::new(),
            RendererContext::Renderer3D,
        )
        .expect("world sprites construct from empty settings");
    assert_eq!(feature.id(), "acacia::world_sprites");
    assert_eq!(feature.name(), "World Sprites");
    assert!(
        registry
            .construct(
                "acacia::world_sprites",
                &acacia_binary::Table::new(),
                RendererContext::Renderer2D,
            )
            .is_err()
    );
}

#[test]
fn registers_exactly_the_rendering2d_catalog_features() {
    use acacia_render::config::authored_feature_catalog;

    let mut registry = RenderFeatureConstructorRegistry::new();
    register_authored_feature_constructors(&mut registry);
    for descriptor in authored_feature_catalog() {
        let expected = descriptor.required_package == "acacia-rendering2d";
        assert_eq!(
            registry.contains(descriptor.feature_id),
            expected,
            "feature {} presence must match its acacia-rendering2d ownership",
            descriptor.feature_id
        );
    }
}

#[test]
fn constructs_sprites_feature_from_empty_settings() {
    use acacia_render::config::RendererContext;

    let mut registry = RenderFeatureConstructorRegistry::new();
    register_authored_feature_constructors(&mut registry);
    let feature = registry
        .construct(
            "acacia::sprites",
            &acacia_binary::Table::new(),
            RendererContext::Renderer3D,
        )
        .expect("sprites constructs from empty settings");
    assert_eq!(feature.id(), "acacia::sprites");
}

#[test]
fn the_interleaved_plugin_lists_each_camera2d_with_its_priority_in_render_order() {
    use crate::camera2d::Camera2D;
    use acacia_ecs::GlobalTransform2D;
    use acacia_render::InterleavedCameraJobs;

    let mut app = App::new();
    app.add_plugin(InterleavedCamera2DPlugin);
    app.world.register_component::<Camera2D>("Camera2D");
    app.world
        .register_component::<GlobalTransform2D>("GlobalTransform2D");
    let mut spawn = |priority| {
        let entity = app.world.spawn();
        app.world.add_component(
            entity,
            Camera2D {
                priority,
                ..Default::default()
            },
        );
        app.world
            .add_component(entity, GlobalTransform2D::default());
        entity
    };
    let high = spawn(1);
    let low = spawn(-2);

    let jobs = *app.world.resource::<InterleavedCameraJobs>();
    assert_eq!((jobs.cameras)(&app.world), vec![(low, -2), (high, 1)]);
}

/// The live pipeline of a mixed build ends in the 3D post chain, which would
/// overwrite what earlier cameras drew, so a Camera2D job paints the frame.
#[test]
fn the_interleaved_plugin_draws_camera2d_jobs_straight_into_the_frame() {
    use acacia_render::{CameraRenderers, CameraSourceKind, FRAME_TARGET_GRAPH_OUTPUT};

    let mut app = App::new();
    let mut pipeline = RenderPipeline::new();
    for id in [
        "acacia::opaque_unlit",
        "acacia::tonemap",
        "acacia::composite",
    ] {
        pipeline.add_feature(Box::new(TestFeature { id }));
    }
    app.add_resource(pipeline);
    app.add_plugin(InterleavedCamera2DPlugin);

    let renderers = app.world.resource::<CameraRenderers>();
    let info = renderers
        .kind_pipeline(CameraSourceKind::Camera2D)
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
        .kind_pipeline(CameraSourceKind::Camera2D)
        .expect("a Camera2D chain")
        .feature_info();
    let ids: Vec<&'static str> = info.iter().map(|feature| feature.id).collect();
    assert_eq!(ids, vec!["acacia::sprites", "acacia::light2d"]);
    assert!(
        info[0]
            .produces
            .contains(&PipelineSlot::Color(SPRITE_COLOR_TARGET.to_string()))
    );
    assert!(info[0].produces.contains(&PipelineSlot::Color(
        acacia_light2d::SHADOW_MAP_2D_NAME.into()
    )));
    assert_eq!(
        info[1].produces,
        vec![PipelineSlot::Color(FRAME_TARGET_GRAPH_OUTPUT.to_string())]
    );
    let pipeline = renderers.kind_pipeline(CameraSourceKind::Camera2D).unwrap();
    assert!(pipeline.validate().is_ok());
    let mut graph = acacia_render::RenderGraph::new(64, 64);
    pipeline.build_graph(&mut graph, &app.world);
    graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);
    let compiled = graph
        .compile()
        .expect("the lit sprite output consumes its shadow map");
    let passes = acacia_render::debug::compiled_pass_names(&graph, &compiled);
    assert_eq!(passes, ["shadow2d", "sprites", "light2d"]);
}
