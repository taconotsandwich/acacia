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
    let mut renderer = config("AcaciaRenderer3DAsset", Vec::new());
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
        merge_pipeline_config_into(&authored, &mut pipeline, |_id, _settings, _context| {
            Ok(unplaced("plugin::fog"))
        })
        .expect("a placed entry merges");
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
        merge_pipeline_config_into(&renderer_3d(entries), &mut pipeline, |id, _settings, _context| {
            Ok(unplaced(if id == "plugin::a" { "plugin::a" } else { "plugin::b" }))
        })
        .expect("placed entries merge");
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

    merge_pipeline_config_into(&authored, &mut pipeline, |_id, _settings, _context| {
        panic!("Keep must not construct a feature");
    })
    .expect("an order merges");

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
    merge_pipeline_config_into(&unmoved, &mut pipeline, |_id, _settings, _context| {
        panic!("Keep must not construct a feature");
    })
    .expect("a settings-less keep merges");
    assert_eq!(ids_of(&pipeline), baseline);

    let moved = renderer_3d(vec![placed_entry(
        "acacia::sky",
        Some(RenderPassEvent::PrePasses),
        None,
    )]);
    merge_pipeline_config_into(&moved, &mut pipeline, |_id, _settings, _context| {
        panic!("Keep must not construct a feature");
    })
    .expect("a placed keep merges");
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

    let error = merge_pipeline_config_into(&authored, &mut pipeline, |id, _settings, _context| {
        Ok(if id == "acacia::bloom" {
            tagged("acacia::bloom", "rebuilt")
        } else {
            unplaced("plugin::fog")
        })
    })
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

    let error = merge_pipeline_config_into(&authored, &mut pipeline, |_id, _settings, _context| {
        panic!("Keep must not construct a feature");
    })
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

#[test]
fn the_construction_context_follows_the_live_pipeline_shape() {
    use CameraSourceKind::{Camera2D, Camera3D};
    for (baseline, expected) in [
        (&["acacia::sprites"][..], Camera2D),
        (&["acacia::sprites", "acacia::tonemap"][..], Camera2D),
        // No sprites, so nothing makes this a 2D player shape.
        (&["acacia::tonemap", "acacia::composite"][..], Camera3D),
        // The editor's combined viewport hosts sprites beside a 3D chain.
        (&["acacia::opaque", "acacia::sprites"][..], Camera3D),
        (&["acacia::gbuffer", "acacia::sprites"][..], Camera3D),
    ] {
        let mut pipeline = pipeline_of(baseline);
        let authored = config("AcaciaRenderer3DAsset", vec![("acacia::bloom", true, Table::new())]);
        let mut constructed_for = None;
        merge_pipeline_config_into(&authored, &mut pipeline, |_id, _settings, context| {
            constructed_for = Some(context);
            Ok(tagged("acacia::bloom", "rebuilt"))
        })
        .expect("absent bloom merges");
        assert_eq!(constructed_for, Some(expected), "baseline {baseline:?}");
    }
}

#[test]
fn a_2d_renderer_is_refused_by_a_pipeline_without_sprites() {
    let baseline = ["acacia::tonemap", "acacia::composite"];
    let mut pipeline = pipeline_of(&baseline);
    let authored = config("AcaciaRenderer2DAsset", vec![("acacia::bloom", true, Table::new())]);

    let error = merge_pipeline_config_into(&authored, &mut pipeline, |_id, _settings, _context| {
        panic!("a refused renderer must not construct a feature");
    })
    .expect_err("a pipeline without sprites cannot host a 2D renderer");

    assert!(matches!(error, RenderConfigError::MissingSpritesHost), "{error}");
    assert_eq!(ids_of(&pipeline), baseline);
}
