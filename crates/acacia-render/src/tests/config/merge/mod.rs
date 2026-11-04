use super::*;
use acacia_binary::Value;
use acacia_ecs::World;

/// Stub feature whose `name()` reports a caller-set tag, so tests can tell a
/// kept plugin-built instance ("baseline") from a reconstructed one
/// ("rebuilt") through `feature_info`.
struct TaggedFeature {
    id: &'static str,
    tag: &'static str,
}

impl RenderFeature for TaggedFeature {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> &str {
        self.tag
    }
    fn build(&self, _graph: &mut crate::RenderGraph, _world: &World) {}
}

fn config(asset_type: &str, features: Vec<(&str, bool, Table)>) -> PipelineConfig {
    PipelineConfig {
        asset_type: Some(asset_type.to_string()),
        rendering_path: None,
        isometric_angle: None,
        features: features
            .into_iter()
            .map(|(id, enabled, settings)| crate::FeatureConfig {
                id: id.to_string(),
                enabled,
                settings,
            })
            .collect(),
    }
}

#[test]
fn keep_repositions_present_feature_after_composite_without_constructing() {
    // 2D context: an authored ui_overlay with empty settings is kept, not
    // rebuilt, and repositioned to its canonical home after composite --
    // exactly where a Replace would land it. build_feature must never run.
    let mut pipeline = RenderPipeline::new();
    for id in ["acacia::sprites", "acacia::ui_overlay", "acacia::composite"] {
        pipeline.add_feature(Box::new(TaggedFeature {
            id,
            tag: "baseline",
        }));
    }

    let config = config(
        "AcaciaRendererAsset2D",
        vec![("acacia::ui_overlay", true, Table::new())],
    );

    merge_pipeline_config_into(&config, &mut pipeline, |_id, _settings, _context| {
        panic!("Keep must not construct a feature");
    })
    .expect("settings-less keep merges");

    let info = pipeline.feature_info();
    let ids: Vec<&str> = info.iter().map(|f| f.id).collect();
    assert_eq!(
        ids,
        vec!["acacia::sprites", "acacia::composite", "acacia::ui_overlay"]
    );
    let overlay = info
        .iter()
        .find(|f| f.id == "acacia::ui_overlay")
        .expect("overlay present");
    assert_eq!(
        overlay.name, "baseline",
        "kept instance must not be rebuilt"
    );
}

#[test]
fn non_empty_settings_reconstruct_present_feature() {
    // A present feature authored with a non-empty settings table keeps
    // today's behavior: reconstructed via build_feature, replacing the
    // baseline instance in place.
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(TaggedFeature {
        id: "acacia::tonemap",
        tag: "baseline",
    }));

    let mut settings = Table::new();
    settings.insert("contrast".to_string(), Value::Integer(1));
    let config = config(
        "AcaciaRendererAsset3D",
        vec![("acacia::tonemap", true, settings)],
    );

    merge_pipeline_config_into(&config, &mut pipeline, |_id, _settings, _context| {
        Ok(Box::new(TaggedFeature {
            id: "acacia::tonemap",
            tag: "rebuilt",
        }))
    })
    .expect("non-empty settings merge");

    let info = pipeline.feature_info();
    let tonemap = info
        .iter()
        .find(|f| f.id == "acacia::tonemap")
        .expect("tonemap present");
    assert_eq!(
        tonemap.name, "rebuilt",
        "non-empty settings must reconstruct the feature"
    );
}

#[test]
fn empty_settings_keep_merges_without_a_registered_constructor() {
    // A plugin-only present feature with empty authored settings must merge
    // even when build_feature would reject it: the Keep path never
    // constructs, which is intentionally more permissive than reconstruct.
    let mut pipeline = RenderPipeline::new();
    for id in ["acacia::sprites", "acacia::ui_overlay"] {
        pipeline.add_feature(Box::new(TaggedFeature {
            id,
            tag: "baseline",
        }));
    }

    let config = config(
        "AcaciaRendererAsset2D",
        vec![
            ("acacia::sprites", true, Table::new()),
            ("acacia::ui_overlay", true, Table::new()),
        ],
    );

    merge_pipeline_config_into(&config, &mut pipeline, |id, _settings, _context| {
        Err(format!("no constructor registered for \"{id}\""))
    })
    .expect("empty-settings keep merges without a constructor");

    let ids: Vec<&str> = pipeline.feature_info().iter().map(|f| f.id).collect();
    assert_eq!(ids, vec!["acacia::sprites", "acacia::ui_overlay"]);
}

#[test]
fn canonical_insert_index_skips_unknown_anchors() {
    // bloom (rank 130) inserts before tonemap (150), after an unknown
    // plugin-only id that must not pull the insertion earlier.
    let existing = [
        "acacia::opaque_unlit",
        "acacia::lit_gpu_cull",
        "acacia::tonemap",
    ];
    let rank = canonical_feature_rank("acacia::bloom").unwrap();
    assert_eq!(canonical_insert_index(&existing, rank), 2);
}

#[test]
fn canonical_2d_context_prefers_2d_ranks() {
    // In the 2D context composite (150) sorts before ui_overlay (160),
    // the inverse of the 3D ordering.
    let existing = ["acacia::sprites", "acacia::ui_overlay"];
    let composite_rank =
        canonical_feature_rank_in_context("acacia::composite", RendererContext::Renderer2D)
            .unwrap();
    assert_eq!(
        canonical_insert_index_in_context(&existing, composite_rank, RendererContext::Renderer2D,),
        1
    );
}

/// Every id the 3D renderer table ranks, in the order it ranks them. The 2D
/// table numbers its ids apart, so [`CANONICAL_2D_IDS`] covers those. Sprites and
/// `acacia::light2d` are in both: a `Camera2D` layer also draws on a 3D chain.
const CANONICAL_3D_IDS: [&str; 36] = [
    "acacia::shadow_csm",
    "acacia::terrain_shadow",
    "acacia::reflection_probes",
    "acacia::light_clusters",
    "acacia::gbuffer",
    "acacia::terrain_gbuffer",
    "acacia::depth_copy",
    "acacia::decals",
    "acacia::ssao",
    "acacia::contact_shadows",
    "acacia::ssr",
    "acacia::deferred_lighting",
    "acacia::subsurface",
    "acacia::opaque_unlit",
    "acacia::terrain_forward",
    "acacia::object_motion",
    "acacia::volumetric",
    "acacia::sky",
    "acacia::water",
    "acacia::transparent",
    "acacia::depth_of_field",
    "acacia::world_sprites",
    "acacia::ssr_scene_history",
    "acacia::exposure",
    "acacia::temporal_aa",
    "acacia::motion_blur",
    "acacia::bloom",
    "acacia::color_grading",
    "acacia::tonemap",
    "acacia::sprites",
    "acacia::light2d",
    "acacia::ui_world_space",
    "acacia::ui_screen_camera",
    "acacia::ui_overlay",
    "acacia::anti_aliasing",
    "acacia::composite",
];

fn rank_3d(id: &str) -> u32 {
    canonical_feature_rank(id).unwrap_or_else(|| panic!("{id} must have a 3D rank"))
}

#[test]
fn canonical_3d_ranks_are_distinct_and_ordered() {
    let ranks: Vec<u32> = CANONICAL_3D_IDS.iter().copied().map(rank_3d).collect();
    let mut distinct = ranks.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        ranks.len(),
        "3D ranks must not tie: {ranks:?}"
    );

    let mut sorted = ranks.clone();
    sorted.sort_unstable();
    assert_eq!(
        sorted, ranks,
        "3D ranks must ascend with the 3D chain order"
    );
    // No authored config can name the SSR history, so the validator never sees
    // this pair and only the rank keeps subsurface light in the retained colour.
    assert!(rank_3d("acacia::subsurface") < rank_3d("acacia::ssr_scene_history"));
    // The UI passes write "ldr" and anti_aliasing snapshots it into
    // "anti_aliased_ldr", which composite then prefers.
    for ui in [
        "acacia::ui_world_space",
        "acacia::ui_screen_camera",
        "acacia::ui_overlay",
    ] {
        assert!(
            rank_3d(ui) < rank_3d("acacia::anti_aliasing"),
            "{ui} must precede anti_aliasing so its ldr write survives"
        );
    }
    assert!(rank_3d("acacia::anti_aliasing") < rank_3d("acacia::composite"));
}

#[test]
fn renderer_3d_insert_places_anti_aliasing_after_the_ui_passes() {
    // The regression: anti_aliasing ranked before the UI passes, so an absent
    // authored anti_aliasing was inserted between tonemap and the HUD. It then
    // snapshotted the pre-UI "ldr" into "anti_aliased_ldr", composite bound to
    // that snapshot, and every UI pass's "ldr" write was silently dropped.
    let mut pipeline = RenderPipeline::new();
    for id in [
        "acacia::opaque_unlit",
        "acacia::tonemap",
        "acacia::ui_world_space",
        "acacia::ui_screen_camera",
        "acacia::ui_overlay",
        "acacia::composite",
    ] {
        pipeline.add_feature(Box::new(TaggedFeature {
            id,
            tag: "baseline",
        }));
    }

    let config = config(
        "AcaciaRendererAsset3D",
        vec![("acacia::anti_aliasing", true, Table::new())],
    );

    merge_pipeline_config_into(&config, &mut pipeline, |_id, _settings, _context| {
        Ok(Box::new(TaggedFeature {
            id: "acacia::anti_aliasing",
            tag: "rebuilt",
        }))
    })
    .expect("absent anti_aliasing merges into a 3D baseline");

    let ids: Vec<&str> = pipeline.feature_info().iter().map(|f| f.id).collect();
    assert_eq!(
        ids,
        vec![
            "acacia::opaque_unlit",
            "acacia::tonemap",
            "acacia::ui_world_space",
            "acacia::ui_screen_camera",
            "acacia::ui_overlay",
            "acacia::anti_aliasing",
            "acacia::composite"
        ]
    );
}

/// Every id a 2D chain can host, in the order the 2D table ranks them.
const CANONICAL_2D_IDS: [&str; 10] = [
    "acacia::sprites",
    "acacia::bloom",
    "acacia::color_grading",
    "acacia::tonemap",
    "acacia::light2d",
    "acacia::ui_world_space",
    "acacia::ui_screen_camera",
    "acacia::anti_aliasing",
    "acacia::composite",
    "acacia::ui_overlay",
];

fn rank_2d(id: &str) -> u32 {
    canonical_feature_rank_in_context(id, RendererContext::Renderer2D)
        .unwrap_or_else(|| panic!("{id} must have a 2D rank"))
}

#[test]
fn canonical_2d_ranks_are_distinct_and_ordered() {
    // A rank the 2D table lacks falls back to the 3D table, whose numbers live
    // in a different space: tonemap would land on composite's rank (a tie the
    // insert path resolves by appending after it) and anti_aliasing past it.
    let ranks: Vec<u32> = CANONICAL_2D_IDS.iter().copied().map(rank_2d).collect();
    let mut distinct = ranks.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        ranks.len(),
        "2D ranks must not tie: {ranks:?}"
    );

    let mut sorted = ranks.clone();
    sorted.sort_unstable();
    assert_eq!(
        sorted, ranks,
        "2D ranks must ascend with the 2D chain order"
    );
    assert!(rank_2d("acacia::tonemap") < rank_2d("acacia::composite"));
    assert!(rank_2d("acacia::anti_aliasing") < rank_2d("acacia::composite"));
}

#[test]
fn two_d_insert_places_anti_aliasing_before_composite() {
    // The regression: anti_aliasing writes "anti_aliased_ldr" for composite to
    // read, so an insert after composite orphans that write and the frame graph
    // refuses to execute.
    let mut pipeline = RenderPipeline::new();
    for id in ["acacia::sprites", "acacia::tonemap", "acacia::composite"] {
        pipeline.add_feature(Box::new(TaggedFeature {
            id,
            tag: "baseline",
        }));
    }

    let config = config(
        "AcaciaRendererAsset2D",
        vec![("acacia::anti_aliasing", true, Table::new())],
    );

    merge_pipeline_config_into(&config, &mut pipeline, |_id, _settings, _context| {
        Ok(Box::new(TaggedFeature {
            id: "acacia::anti_aliasing",
            tag: "rebuilt",
        }))
    })
    .expect("absent anti_aliasing merges");

    let ids: Vec<&str> = pipeline.feature_info().iter().map(|f| f.id).collect();
    assert_eq!(
        ids,
        vec![
            "acacia::sprites",
            "acacia::tonemap",
            "acacia::anti_aliasing",
            "acacia::composite"
        ]
    );
}

#[test]
fn two_d_baseline_merges_the_full_authored_post_chain() {
    // The shape a 2D-only player boots with: the shared post chain installed
    // before the 2D package plugins, then the swapchain overlay after composite.
    let mut pipeline = RenderPipeline::new();
    for id in [
        "acacia::sprites",
        "acacia::tonemap",
        "acacia::composite",
        "acacia::ui_overlay",
    ] {
        pipeline.add_feature(Box::new(TaggedFeature {
            id,
            tag: "baseline",
        }));
    }

    let config = config(
        "AcaciaRendererAsset2D",
        vec![
            ("acacia::sprites", true, Table::new()),
            ("acacia::bloom", true, Table::new()),
            ("acacia::tonemap", true, Table::new()),
            ("acacia::anti_aliasing", true, Table::new()),
            ("acacia::composite", true, Table::new()),
        ],
    );

    merge_pipeline_config_into(&config, &mut pipeline, |id, _settings, _context| {
        let id: &'static str = match id {
            "acacia::bloom" => "acacia::bloom",
            "acacia::anti_aliasing" => "acacia::anti_aliasing",
            other => return Err(format!("unexpected construction of \"{other}\"")),
        };
        Ok(Box::new(TaggedFeature { id, tag: "rebuilt" }))
    })
    .expect("full authored 2D post chain merges");

    let ids: Vec<&str> = pipeline.feature_info().iter().map(|f| f.id).collect();
    assert_eq!(
        ids,
        vec![
            "acacia::sprites",
            "acacia::bloom",
            "acacia::tonemap",
            "acacia::anti_aliasing",
            "acacia::composite",
            "acacia::ui_overlay"
        ]
    );
}

#[test]
fn carried_features_land_at_their_ranks_with_their_enabled_state() {
    let mut previous = RenderPipeline::new();
    for (id, enabled) in [
        ("plugin::first", true),
        ("acacia::shadow_csm", true),
        ("plugin::cull", false),
        ("acacia::opaque_unlit", true),
        ("acacia::ssr", true),
        ("acacia::composite", true),
        ("plugin::last", true),
    ] {
        let feature = Box::new(TaggedFeature {
            id,
            tag: "previous",
        });
        previous.add_feature_enabled(feature, enabled);
    }
    let mut pipeline = RenderPipeline::new();
    for id in [
        "acacia::shadow_csm",
        "acacia::opaque_unlit",
        "acacia::transparent",
        "acacia::tonemap",
        "acacia::composite",
    ] {
        pipeline.add_feature(Box::new(TaggedFeature { id, tag: "built" }));
    }

    // `acacia::ssr` is carried though the canonical table ranks it, so it
    // takes its own rank rather than that of the feature before it.
    carry_over_features(&mut pipeline, previous, |id| {
        id.starts_with("plugin::") || id == "acacia::ssr"
    });

    let info = pipeline.feature_info();
    assert_eq!(
        info.iter().map(|f| (f.id, f.enabled)).collect::<Vec<_>>(),
        [
            ("plugin::first", true),
            ("acacia::shadow_csm", true),
            ("plugin::cull", false),
            ("acacia::ssr", true),
            ("acacia::opaque_unlit", true),
            ("acacia::transparent", true),
            ("acacia::tonemap", true),
            ("acacia::composite", true),
            ("plugin::last", true),
        ]
    );
}

mod default_aa;
mod placement;
