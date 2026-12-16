use super::*;

struct DefaultTemporal;

impl AcaciaRenderFeature for DefaultTemporal {
    fn id(&self) -> &'static str {
        "acacia::temporal_anti_aliasing"
    }
    fn name(&self) -> &str {
        "Default temporal resolve"
    }
    fn jitter(&self) -> bool {
        true
    }
    fn build(&self, _graph: &mut crate::RenderGraph, _world: &World) {}
}

fn screen_aa_enabled(pipeline: &AcaciaRenderPipeline) -> bool {
    pipeline
        .feature_info()
        .iter()
        .find(|feature| feature.id == "acacia::anti_aliasing")
        .expect("the screen-AA feature stays in the pipeline")
        .enabled
}

fn returns_to_default(screen_enabled: bool) {
    let mut pipeline = AcaciaRenderPipeline::new();
    pipeline.add_feature(Box::new(DefaultTemporal));
    pipeline.add_feature_enabled(
        Box::new(TaggedFeature {
            id: "acacia::anti_aliasing",
            tag: "screen AA",
        }),
        false,
    );
    let world = World::new();
    assert!(pipeline.jitters(&world));
    let authored = config(
        "AcaciaRenderer3DAsset",
        vec![("acacia::anti_aliasing", screen_enabled, Table::new())],
    );
    merge_pipeline_config_into(&authored, &mut pipeline, |_, _, _| {
        panic!("existing features need no construction");
    })
    .unwrap();
    assert!(!pipeline.jitters(&world), "an explicit AA choice overrides the default");
    assert_eq!(
        screen_aa_enabled(&pipeline),
        screen_enabled,
        "an explicit AA choice keeps its authored state"
    );
    let default = config("AcaciaRenderer3DAsset", Vec::new());
    merge_pipeline_config_into(&default, &mut pipeline, |_, _, _| {
        panic!("returning to the default needs no construction");
    })
    .unwrap();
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
    let mut pipeline = AcaciaRenderPipeline::new();
    pipeline.add_feature(Box::new(TaggedFeature {
        id: "acacia::anti_aliasing",
        tag: "screen AA",
    }));
    let unnamed = config("AcaciaRenderer3DAsset", Vec::new());
    merge_pipeline_config_into(&unnamed, &mut pipeline, |_, _, _| {
        panic!("existing features need no construction");
    })
    .unwrap();
    assert!(screen_aa_enabled(&pipeline));
}
