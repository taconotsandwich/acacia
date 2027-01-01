use super::*;

/// An authored entry for `id` that places it at `event` and `order`.
fn placed_entry(id: &str, event: Option<RenderPassEvent>, order: Option<i32>) -> AcaciaRenderFeatureConfig {
    AcaciaRenderFeatureConfig {
        id: id.into(),
        enabled: true,
        settings: Table::new(),
        event,
        order,
    }
}

fn renderer_3d(features: Vec<AcaciaRenderFeatureConfig>) -> AcaciaRendererConfig {
    let mut renderer = config("acacia.render.renderer3d", Vec::new());
    renderer.features = features;
    renderer
}

/// A plugin feature with no event of its own.
fn unplaced(id: &'static str) -> Box<TaggedFeature> {
    Box::new(TaggedFeature {
        id,
        tag: "rebuilt",
        place: None,
    })
}

#[test]
fn an_authored_feature_lands_between_the_neighbours_its_event_and_order_name() {
    let baseline = [
        "acacia::opaque",
        "acacia::transparent",
        "acacia::tonemap",
        "acacia::composite",
    ];
    for (event, order, expected) in [
        (
            RenderPassEvent::Transparents,
            200,
            [
                "acacia::opaque",
                "plugin::fog",
                "acacia::transparent",
                "acacia::tonemap",
                "acacia::composite",
            ],
        ),
        (
            RenderPassEvent::Transparents,
            400,
            [
                "acacia::opaque",
                "acacia::transparent",
                "plugin::fog",
                "acacia::tonemap",
                "acacia::composite",
            ],
        ),
        (
            RenderPassEvent::PostProcessing,
            600,
            [
                "acacia::opaque",
                "acacia::transparent",
                "acacia::tonemap",
                "plugin::fog",
                "acacia::composite",
            ],
        ),
    ] {
        let mut pipeline = pipeline_of(&baseline);
        let authored = renderer_3d(vec![placed_entry("plugin::fog", Some(event), Some(order))]);
        let registry = registry_with(&["plugin::fog"], |id, _kind| Ok(unplaced(id)));
        merge_pipeline_config_into(&authored, &mut pipeline, &registry).expect("a placed entry merges");
        assert_eq!(ids_of(&pipeline), expected, "{event:?} {order}");
    }
}

#[test]
fn authored_features_at_the_same_order_break_by_id() {
    for authored in [["plugin::b", "plugin::a"], ["plugin::a", "plugin::b"]] {
        let mut pipeline = pipeline_of(&["acacia::opaque", "acacia::tonemap"]);
        let entries = authored
            .iter()
            .map(|id| placed_entry(id, Some(RenderPassEvent::AfterOpaques), Some(0)))
            .collect();
        let registry = registry_with(&["plugin::a", "plugin::b"], |id, _kind| Ok(unplaced(id)));
        merge_pipeline_config_into(&renderer_3d(entries), &mut pipeline, &registry).expect("placed entries merge");
        assert_eq!(
            ids_of(&pipeline),
            ["acacia::opaque", "plugin::a", "plugin::b", "acacia::tonemap"],
            "authored {authored:?}"
        );
    }
}

#[test]
fn an_authored_order_alone_moves_a_feature_within_its_own_event() {
    let mut pipeline = pipeline_of(&["acacia::temporal_anti_aliasing", "acacia::bloom", "acacia::tonemap"]);
    let authored = renderer_3d(vec![placed_entry("acacia::tonemap", None, Some(100))]);

    merge_pipeline_config_into(&authored, &mut pipeline, &builtins()).expect("an order merges");

    assert_eq!(
        ids_of(&pipeline),
        ["acacia::temporal_anti_aliasing", "acacia::tonemap", "acacia::bloom"]
    );
    let tonemap = pipeline
        .feature_info()
        .into_iter()
        .find(|f| f.id == "acacia::tonemap")
        .unwrap();
    assert_eq!(
        (tonemap.event, tonemap.order),
        (Some(RenderPassEvent::PostProcessing), 100)
    );
    assert_eq!(tonemap.name, "baseline", "a kept feature is placed, not rebuilt");
}

#[test]
fn keep_moves_a_present_feature_only_when_its_entry_names_a_place() {
    let baseline = ["acacia::shadow", "acacia::opaque", "acacia::sky", "acacia::tonemap"];
    let mut pipeline = pipeline_of(&baseline);
    let unmoved = renderer_3d(vec![placed_entry("acacia::sky", None, None)]);
    merge_pipeline_config_into(&unmoved, &mut pipeline, &builtins()).expect("a settings-less keep merges");
    assert_eq!(ids_of(&pipeline), baseline);

    let moved = renderer_3d(vec![placed_entry(
        "acacia::sky",
        Some(RenderPassEvent::PrePasses),
        None,
    )]);
    merge_pipeline_config_into(&moved, &mut pipeline, &builtins()).expect("a placed keep merges");
    assert_eq!(
        ids_of(&pipeline),
        ["acacia::shadow", "acacia::sky", "acacia::opaque", "acacia::tonemap"]
    );
}

#[test]
fn a_feature_with_no_event_to_place_it_at_is_a_typed_error() {
    let baseline = ["acacia::opaque", "acacia::tonemap"];
    let mut pipeline = pipeline_of(&baseline);
    let authored = renderer_3d(vec![
        placed_entry("acacia::bloom", None, None),
        placed_entry("plugin::fog", None, Some(100)),
    ]);

    let registry = registry_with(&["acacia::bloom", "plugin::fog"], |id, _kind| {
        Ok(if id == "acacia::bloom" {
            tagged(id, "rebuilt")
        } else {
            unplaced(id)
        })
    });
    let error = merge_pipeline_config_into(&authored, &mut pipeline, &registry)
        .expect_err("an order with no event places nothing");

    assert!(
        matches!(&error, RenderConfigError::MissingFeatureEvent { id } if id == "plugin::fog"),
        "{error}"
    );
    assert_eq!(
        ids_of(&pipeline),
        baseline,
        "a refused merge leaves the pipeline as it was"
    );
}

#[test]
fn keeping_a_present_feature_with_no_event_at_a_new_order_is_a_typed_error() {
    let mut pipeline = pipeline_of(&["acacia::opaque"]);
    pipeline.add_feature(unplaced("plugin::fog"));
    let authored = renderer_3d(vec![placed_entry("plugin::fog", None, Some(100))]);

    let error = merge_pipeline_config_into(&authored, &mut pipeline, &builtins())
        .expect_err("an order with no event places nothing");

    assert!(
        matches!(&error, RenderConfigError::MissingFeatureEvent { id } if id == "plugin::fog"),
        "{error}"
    );
    assert_eq!(ids_of(&pipeline), ["acacia::opaque", "plugin::fog"]);
}

#[test]
fn a_configured_feature_takes_the_event_and_order_its_entry_names_over_its_own() {
    let mut pipeline = pipeline_of(&["acacia::opaque", "acacia::tonemap"]);
    let mut entry = placed_entry("acacia::bloom", Some(RenderPassEvent::AfterOpaques), None);
    entry.enabled = false;

    add_configured_feature(&mut pipeline, tagged("acacia::bloom", "added"), &entry).expect("the entry names an event");

    let info = pipeline.feature_info();
    assert_eq!(
        ids_of(&pipeline),
        ["acacia::opaque", "acacia::bloom", "acacia::tonemap"]
    );
    let bloom = info.iter().find(|f| f.id == "acacia::bloom").unwrap();
    assert_eq!(
        (bloom.event, bloom.order, bloom.enabled),
        (Some(RenderPassEvent::AfterOpaques), 200, false),
        "the order the entry leaves out is the feature's own"
    );
}

#[test]
fn a_configured_feature_with_no_event_is_refused() {
    let mut pipeline = pipeline_of(&["acacia::opaque"]);

    let error = add_configured_feature(
        &mut pipeline,
        unplaced("plugin::fog"),
        &placed_entry("plugin::fog", None, None),
    )
    .expect_err("nothing names an event");

    assert!(
        matches!(&error, RenderConfigError::MissingFeatureEvent { id } if id == "plugin::fog"),
        "{error}"
    );
    assert_eq!(ids_of(&pipeline), ["acacia::opaque"]);
}

/// The kind the bloom stand-in a merge into `pipeline` constructs was
/// constructed for, with `registry` describing the rest.
fn constructed_kind(mut pipeline: AcaciaRenderer, mut registry: RenderFeatureConstructorRegistry) -> String {
    registry.register(
        RenderFeatureDescriptor::new("acacia::bloom", "StandInFeatureAsset"),
        |kind| {
            Ok(tagged(
                "acacia::bloom",
                match kind {
                    CameraSourceKind::Camera2D => "Camera2D",
                    _ => "Camera3D",
                },
            ))
        },
    );
    let authored = config("acacia.render.renderer3d", vec![("acacia::bloom", true, Table::new())]);
    merge_pipeline_config_into(&authored, &mut pipeline, &registry).expect("absent bloom merges");
    pipeline
        .feature_info()
        .into_iter()
        .find(|feature| feature.id == "acacia::bloom")
        .unwrap()
        .name
}

#[test]
fn the_construction_context_follows_the_live_pipeline_shape() {
    for (baseline, expected) in [
        (&["acacia::sprites"][..], "Camera2D"),
        (&["acacia::sprites", "acacia::tonemap"][..], "Camera2D"),
        // Nothing serves Camera2D alone, so nothing makes this a 2D player shape.
        (&["acacia::tonemap", "acacia::composite"][..], "Camera3D"),
        // The editor's combined viewport hosts sprites beside a 3D chain.
        (&["acacia::opaque", "acacia::sprites"][..], "Camera3D"),
        (&["acacia::gbuffer", "acacia::sprites"][..], "Camera3D"),
    ] {
        assert_eq!(
            constructed_kind(pipeline_of(baseline), builtins()),
            expected,
            "baseline {baseline:?}"
        );
    }
}

#[test]
fn the_kinds_its_features_serve_alone_shape_a_pipeline_whatever_their_ids() {
    let described = |kinds: &[CameraSourceKind]| {
        let mut registry = RenderFeatureConstructorRegistry::new();
        for (id, kinds) in [
            ("game::layer", kinds),
            ("game::scene", &[CameraSourceKind::Camera3D][..]),
        ] {
            registry.register(
                RenderFeatureDescriptor::new(id, "StandInFeatureAsset").with_kinds(kinds),
                |_kind| Err("stand-ins present in the pipeline are not constructed".into()),
            );
        }
        registry
    };
    let only_2d = &[CameraSourceKind::Camera2D][..];
    let both = &[CameraSourceKind::Camera3D, CameraSourceKind::Camera2D][..];
    let undescribed = RenderFeatureConstructorRegistry::new();
    for (baseline, registry, expected) in [
        (&["game::layer"][..], described(only_2d), "Camera2D"),
        (&["game::layer"][..], described(both), "Camera3D"),
        (&["game::layer", "game::scene"][..], described(only_2d), "Camera3D"),
        (&["game::layer"][..], undescribed, "Camera3D"),
    ] {
        assert_eq!(
            constructed_kind(pipeline_of(baseline), registry),
            expected,
            "baseline {baseline:?}"
        );
    }
}

#[test]
fn a_2d_renderer_is_refused_by_a_pipeline_without_a_2d_layer() {
    let baseline = ["acacia::tonemap", "acacia::composite"];
    let mut pipeline = pipeline_of(&baseline);
    let authored = config("acacia.render.renderer2d", vec![("acacia::bloom", true, Table::new())]);

    let error = merge_pipeline_config_into(&authored, &mut pipeline, &builtins())
        .expect_err("a pipeline serving no kind alone cannot host a 2D renderer");

    assert!(matches!(error, RenderConfigError::MissingCamera2DHost), "{error}");
    assert_eq!(ids_of(&pipeline), baseline);
}

#[test]
fn a_renderer_draws_its_features_in_the_same_order_whatever_order_it_lists_them_in() {
    let listed = [
        "acacia::shadow",
        "acacia::opaque",
        "acacia::sky",
        "acacia::transparent",
        "acacia::bloom",
        "acacia::tonemap",
        "acacia::ui_overlay",
        "acacia::anti_aliasing",
        "acacia::composite",
    ];
    let merged = |ids: &[&str]| {
        let authored = config(
            "acacia.render.renderer3d",
            ids.iter().map(|id| (*id, true, Table::new())).collect(),
        );
        let mut pipeline = AcaciaRenderer::new();
        merge_pipeline_config_into(&authored, &mut pipeline, &builtins()).expect("the listed features merge");
        ids_of(&pipeline)
    };
    let mut reversed = listed;
    reversed.reverse();

    assert_eq!(merged(&listed), listed);
    assert_eq!(merged(&reversed), listed);
}
