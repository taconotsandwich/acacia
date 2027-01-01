use super::*;
use crate::AcaciaRenderFeature;

struct DefaultTemporal;

impl AcaciaRenderFeature for DefaultTemporal {
    fn id(&self) -> &'static str {
        "acacia::temporal_anti_aliasing"
    }
    fn name(&self) -> &str {
        "Default temporal resolve"
    }
    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::PostProcessing)
    }
    fn jitter(&self) -> bool {
        true
    }
    fn add_passes(&self, _graph: &mut crate::RenderGraph, _ctx: &crate::RenderGraphContext<'_>) {}
}

impl crate::engine::NativeRenderFeature for DefaultTemporal {}

fn screen_aa_enabled(pipeline: &AcaciaRenderer) -> bool {
    pipeline
        .feature_info()
        .iter()
        .find(|feature| feature.id == "acacia::anti_aliasing")
        .expect("the screen-AA feature stays in the pipeline")
        .enabled
}

fn returns_to_default(screen_enabled: bool) {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(DefaultTemporal));
    pipeline.add_feature_enabled(tagged("acacia::anti_aliasing", "screen AA"), false);
    let world = World::new();
    assert!(pipeline.jitters(&world));
    let authored = config(
        "acacia.render.renderer3d",
        vec![("acacia::anti_aliasing", screen_enabled, Table::new())],
    );
    merge_pipeline_config_into(&authored, &mut pipeline, &builtins()).unwrap();
    assert!(!pipeline.jitters(&world), "an explicit AA choice overrides the default");
    assert_eq!(
        screen_aa_enabled(&pipeline),
        screen_enabled,
        "an explicit AA choice keeps its authored state"
    );
    let default = config("acacia.render.renderer3d", Vec::new());
    merge_pipeline_config_into(&default, &mut pipeline, &builtins()).unwrap();
    assert!(
        pipeline.jitters(&world),
        "removing the explicit AA choice restores temporal resolve"
    );
    assert!(
        pipeline
            .feature_info()
            .iter()
            .find(|feature| feature.id == "acacia::anti_aliasing")
            .is_some_and(|feature| !feature.enabled),
        "a retained screen-AA feature must not remain active beside the default"
    );
}

#[test]
fn an_authored_none_choice_can_return_to_default_temporal_aa() {
    returns_to_default(false);
}

#[test]
fn an_authored_fxaa_choice_can_return_to_default_temporal_aa() {
    returns_to_default(true);
}

#[test]
fn a_pipeline_without_temporal_resolve_keeps_its_screen_aa() {
    // Only the temporal resolve is a default for screen AA to give way to.
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(tagged("acacia::anti_aliasing", "screen AA"));
    let unnamed = config("acacia.render.renderer3d", Vec::new());
    merge_pipeline_config_into(&unnamed, &mut pipeline, &builtins()).unwrap();
    assert!(screen_aa_enabled(&pipeline));
}

#[test]
fn a_renderer_of_a_kind_the_default_does_not_serve_leaves_the_choice_as_it_is() {
    let mut pipeline = pipeline_of(&["acacia::sprites"]);
    pipeline.add_feature_enabled(Box::new(DefaultTemporal), false);
    pipeline.add_feature(tagged("acacia::anti_aliasing", "screen AA"));
    let unnamed = config("acacia.render.renderer2d", Vec::new());
    merge_pipeline_config_into(&unnamed, &mut pipeline, &builtins()).unwrap();
    assert!(!pipeline.jitters(&World::new()));
    assert!(screen_aa_enabled(&pipeline));
}

#[test]
fn any_default_a_package_describes_yields_to_the_feature_it_names() {
    let mut registry = RenderFeatureConstructorRegistry::new();
    registry.register(
        RenderFeatureDescriptor::new("game::default", "StandInFeatureAsset").with_yields_to("game::alternative"),
        |_kind| Err("present stand-ins are not constructed".into()),
    );
    let enabled = |pipeline: &AcaciaRenderer| {
        pipeline
            .feature_info()
            .into_iter()
            .map(|feature| (feature.id, feature.enabled))
            .collect::<Vec<_>>()
    };
    let mut pipeline = AcaciaRenderer::new();
    for id in ["game::default", "game::alternative"] {
        pipeline.add_feature(Box::new(TaggedFeature {
            id,
            tag: "baseline",
            place: Some((RenderPassEvent::PostProcessing, 0)),
        }));
    }
    let naming = |ids: &[&str]| {
        config(
            "acacia.render.renderer3d",
            ids.iter().map(|id| (*id, true, Table::new())).collect(),
        )
    };

    merge_pipeline_config_into(&naming(&["game::alternative"]), &mut pipeline, &registry).unwrap();
    assert_eq!(
        enabled(&pipeline),
        [("game::alternative", true), ("game::default", false)]
    );
    merge_pipeline_config_into(&naming(&[]), &mut pipeline, &registry).unwrap();
    assert_eq!(
        enabled(&pipeline),
        [("game::alternative", false), ("game::default", true)]
    );
    merge_pipeline_config_into(
        &naming(&["game::default", "game::alternative"]),
        &mut pipeline,
        &registry,
    )
    .unwrap();
    assert_eq!(
        enabled(&pipeline),
        [("game::alternative", true), ("game::default", true)],
        "a renderer naming both chooses both"
    );
}
