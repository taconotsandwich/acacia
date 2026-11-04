use super::*;

#[test]
fn every_2d_chain_id_has_its_own_2d_rank() {
    // Each must rank in the 2D table itself: the fallback's numbers belong to
    // the 3D table, even for an id they would happen to sort correctly.
    for id in CANONICAL_2D_IDS {
        assert!(
            canonical_2d_feature_rank(id).is_some(),
            "{id} must not fall back to the 3D table"
        );
    }
}

fn pipeline_of(ids: &[&'static str]) -> RenderPipeline {
    let mut pipeline = RenderPipeline::new();
    for &id in ids {
        pipeline.add_feature(Box::new(TaggedFeature {
            id,
            tag: "baseline",
        }));
    }
    pipeline
}

fn ids_of(pipeline: &RenderPipeline) -> Vec<&'static str> {
    pipeline.feature_info().iter().map(|f| f.id).collect()
}

#[test]
fn a_plugin_feature_inserts_between_its_ranked_neighbours() {
    for (earlier, id, later) in [
        (
            "acacia::gbuffer",
            "acacia::terrain_gbuffer",
            "acacia::depth_copy",
        ),
        (
            "acacia::ssao",
            "acacia::contact_shadows",
            "acacia::deferred_lighting",
        ),
        ("acacia::ssao", "acacia::contact_shadows", "acacia::ssr"),
        (
            "acacia::opaque_unlit",
            "acacia::terrain_forward",
            "acacia::object_motion",
        ),
        ("acacia::object_motion", "acacia::volumetric", "acacia::sky"),
        (
            "acacia::world_sprites",
            "acacia::ssr_scene_history",
            "acacia::exposure",
        ),
        (
            "acacia::temporal_aa",
            "acacia::motion_blur",
            "acacia::bloom",
        ),
        (
            "acacia::sprites",
            "acacia::light2d",
            "acacia::ui_world_space",
        ),
    ] {
        let mut pipeline = pipeline_of(&[earlier, later]);
        insert_feature_in_canonical_order(
            &mut pipeline,
            Box::new(TaggedFeature { id, tag: "plugin" }),
        );
        assert_eq!(ids_of(&pipeline), [earlier, id, later]);
    }
}

#[test]
fn keep_repositions_only_up_to_the_plugin_features_around_it() {
    // A feature the canonical table does not rank bounds the move: shadow_csm
    // ranks before gbuffer and transparent before tonemap, yet neither crosses
    // the plugin feature between it and that rank.
    for (kept, before, after) in [
        (
            "acacia::shadow_csm",
            [
                "acacia::gbuffer",
                "plugin::early",
                "acacia::opaque_unlit",
                "acacia::shadow_csm",
                "acacia::sky",
                "plugin::late",
                "acacia::tonemap",
            ],
            [
                "acacia::gbuffer",
                "plugin::early",
                "acacia::shadow_csm",
                "acacia::opaque_unlit",
                "acacia::sky",
                "plugin::late",
                "acacia::tonemap",
            ],
        ),
        (
            "acacia::transparent",
            [
                "acacia::gbuffer",
                "plugin::early",
                "acacia::opaque_unlit",
                "acacia::transparent",
                "acacia::sky",
                "plugin::late",
                "acacia::tonemap",
            ],
            [
                "acacia::gbuffer",
                "plugin::early",
                "acacia::opaque_unlit",
                "acacia::sky",
                "acacia::transparent",
                "plugin::late",
                "acacia::tonemap",
            ],
        ),
    ] {
        let mut pipeline = pipeline_of(&before);
        let authored = config("AcaciaRendererAsset3D", vec![(kept, true, Table::new())]);
        merge_pipeline_config_into(&authored, &mut pipeline, |_id, _settings, _context| {
            panic!("Keep must not construct a feature");
        })
        .expect("settings-less keep merges");
        assert_eq!(ids_of(&pipeline), after);
    }
}

#[test]
fn the_construction_context_follows_the_live_pipeline_shape() {
    use RendererContext::{Renderer2D, Renderer3D};
    for (baseline, expected) in [
        (&["acacia::sprites"][..], Renderer2D),
        (&["acacia::sprites", "acacia::tonemap"][..], Renderer2D),
        // No sprites, so nothing makes this a 2D player shape.
        (&["acacia::tonemap", "acacia::composite"][..], Renderer3D),
        // The editor's combined viewport hosts sprites beside a 3D chain.
        (&["acacia::opaque_unlit", "acacia::sprites"][..], Renderer3D),
        (&["acacia::gbuffer", "acacia::sprites"][..], Renderer3D),
    ] {
        let mut pipeline = pipeline_of(baseline);
        let authored = config(
            "AcaciaRendererAsset3D",
            vec![("acacia::bloom", true, Table::new())],
        );
        let mut constructed_for = None;
        merge_pipeline_config_into(&authored, &mut pipeline, |_id, _settings, context| {
            constructed_for = Some(context);
            Ok(Box::new(TaggedFeature {
                id: "acacia::bloom",
                tag: "rebuilt",
            }))
        })
        .expect("absent bloom merges");
        assert_eq!(constructed_for, Some(expected), "baseline {baseline:?}");
    }
}

#[test]
fn a_2d_renderer_is_refused_by_a_pipeline_without_sprites() {
    let baseline = ["acacia::tonemap", "acacia::composite"];
    let mut pipeline = pipeline_of(&baseline);
    let authored = config(
        "AcaciaRendererAsset2D",
        vec![("acacia::bloom", true, Table::new())],
    );

    let error = merge_pipeline_config_into(&authored, &mut pipeline, |_id, _settings, _context| {
        panic!("a refused renderer must not construct a feature");
    })
    .expect_err("a pipeline without sprites cannot host a 2D renderer");

    assert!(error.contains("does not host acacia::sprites"), "{error}");
    assert_eq!(ids_of(&pipeline), baseline);
}
