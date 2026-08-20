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
        ids.contains(&"acacia::render2d"),
        "RenderPlugin2D failed to register acacia::render2d into RenderPipeline; \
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

#[test]
fn plugin_targets_ldr_before_composite_when_a_3d_pass_produces_hdr() {
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::opaque_unlit",
    }));
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::tonemap",
    }));
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::composite",
    }));
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::ui_overlay",
    }));

    insert_render2d_feature(&mut pipeline, false);

    let info = pipeline.feature_info();
    let ids: Vec<&'static str> = info.iter().map(|feature| feature.id).collect();
    assert_eq!(
        ids,
        vec![
            "acacia::opaque_unlit",
            "acacia::tonemap",
            "acacia::render2d",
            "acacia::composite",
            "acacia::ui_overlay"
        ]
    );
    let sprite = info
        .iter()
        .find(|feature| feature.id == "acacia::render2d")
        .expect("sprite feature should be registered");
    assert!(sprite
        .produces
        .contains(&PipelineSlot::Color("ldr".to_string())));
}

#[test]
fn plugin_targets_sprite_color_when_light2d_active() {
    let mut pipeline = RenderPipeline::new();

    insert_render2d_feature(&mut pipeline, true);

    let sprite = pipeline
        .feature_info()
        .into_iter()
        .find(|feature| feature.id == "acacia::render2d")
        .expect("sprite feature should be registered");
    assert!(sprite
        .produces
        .contains(&PipelineSlot::Color("sprite_color".to_string())));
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

    insert_render2d_feature(&mut pipeline, true);

    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|i| i.id).collect();
    assert_eq!(
        ids,
        vec![
            "acacia::light2d::shadow",
            "acacia::render2d",
            "acacia::light2d"
        ]
    );
}

#[test]
fn registers_exactly_the_render2d_catalog_feature() {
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
fn constructs_render2d_feature_from_empty_settings() {
    use acacia_render::config::RendererContext;

    let mut registry = RenderFeatureConstructorRegistry::new();
    register_authored_feature_constructors(&mut registry);
    let feature = registry
        .construct(
            "acacia::render2d",
            &acacia_binary::Table::new(),
            RendererContext::Renderer3D,
        )
        .expect("render2d constructs from empty settings");
    assert_eq!(feature.id(), "acacia::render2d");
}
