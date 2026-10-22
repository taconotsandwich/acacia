//! An authored 3D renderer drawing with the rendering path it names.

use acacia_render::config::apply_authored_pipeline;
use acacia_render::RenderPipeline;

use super::support::{config_from_toml, pipeline_ids, world_with_baseline};

/// The ids of the features the world's pipeline draws with.
fn enabled_ids(world: &acacia_ecs::World) -> Vec<&'static str> {
    world
        .resource::<RenderPipeline>()
        .feature_info()
        .iter()
        .filter(|feature| feature.enabled)
        .map(|feature| feature.id)
        .collect()
}

#[test]
fn a_forward_renderer_draws_without_the_deferred_features() {
    let mut world = world_with_baseline();
    let before = pipeline_ids(&world);
    let config = config_from_toml(
        r#"type = "AcaciaRendererAsset3D"
rendering_path = 0
"#,
    );
    apply_authored_pipeline(&mut world, &config).expect("apply succeeds");

    // Every feature stays in the pipeline, turned off.
    assert_eq!(pipeline_ids(&world), before);
    assert_eq!(
        enabled_ids(&world),
        [
            "acacia::shadow_csm",
            "acacia::lit_gpu_cull",
            "acacia::opaque_unlit",
            "acacia::sky",
            "acacia::tonemap",
            "acacia::ui_overlay",
            "acacia::composite",
        ]
    );
}

#[test]
fn a_forward_renderer_reports_only_the_deferred_features_it_turns_on() {
    let mut world = world_with_baseline();
    let config = config_from_toml(
        r#"type = "AcaciaRendererAsset3D"
rendering_path = 0

[[features]]
id = "acacia::ssao"
enabled = true

[[features]]
id = "acacia::bloom"
enabled = true
"#,
    );
    let dropped = apply_authored_pipeline(&mut world, &config).expect("apply succeeds");

    // The baseline's deferred features turn off without a word: the renderer
    // did not ask for them.
    assert_eq!(dropped.len(), 1, "{dropped:?}");
    assert!(
        dropped[0].contains("\"acacia::ssao\"") && dropped[0].contains("Forward"),
        "{dropped:?}"
    );
    let enabled = enabled_ids(&world);
    assert!(enabled.contains(&"acacia::bloom"));
    assert!(!enabled.contains(&"acacia::ssao"));
}

#[test]
fn a_forward_plus_renderer_draws_with_its_clustered_lights() {
    let mut world = world_with_baseline();
    let config = config_from_toml(
        r#"type = "AcaciaRendererAsset3D"
rendering_path = 1

[[features]]
id = "acacia::forward_plus_lighting"
enabled = true
"#,
    );
    let dropped = apply_authored_pipeline(&mut world, &config).expect("apply succeeds");

    assert!(dropped.is_empty(), "{dropped:?}");
    let enabled = enabled_ids(&world);
    assert!(enabled.contains(&"acacia::forward_plus_lighting"));
    assert!(!enabled.contains(&"acacia::gbuffer"));
    assert!(enabled.contains(&"acacia::shadow_csm"));
}

#[test]
fn a_forward_plus_renderer_without_its_clustered_lights_reports_it_draws_as_forward() {
    let mut world = world_with_baseline();
    let config = config_from_toml(
        r#"type = "AcaciaRendererAsset3D"
rendering_path = 1
"#,
    );
    let dropped = apply_authored_pipeline(&mut world, &config).expect("apply succeeds");

    assert_eq!(dropped.len(), 1, "{dropped:?}");
    assert!(
        dropped[0].contains("\"acacia::forward_plus_lighting\"")
            && dropped[0].contains("draws as Forward"),
        "{dropped:?}"
    );
}

#[test]
fn a_forward_renderer_draws_without_the_clustered_lights_it_turns_on() {
    let mut world = world_with_baseline();
    let config = config_from_toml(
        r#"type = "AcaciaRendererAsset3D"
rendering_path = 0

[[features]]
id = "acacia::forward_plus_lighting"
enabled = true
"#,
    );
    let dropped = apply_authored_pipeline(&mut world, &config).expect("apply succeeds");

    assert_eq!(dropped.len(), 1, "{dropped:?}");
    assert!(!enabled_ids(&world).contains(&"acacia::forward_plus_lighting"));
}

#[test]
fn a_renderer_naming_no_rendering_path_is_refused() {
    let mut world = world_with_baseline();
    let before = enabled_ids(&world);
    let config = config_from_toml(
        r#"type = "AcaciaRendererAsset3D"
rendering_path = 7

[[features]]
id = "acacia::bloom"
enabled = true
"#,
    );
    assert!(apply_authored_pipeline(&mut world, &config).is_err());
    assert_eq!(enabled_ids(&world), before);
}

#[test]
fn a_renderer_switched_to_forward_and_back_draws_as_one_authored_deferred() {
    let deferred = config_from_toml(
        r#"type = "AcaciaRendererAsset3D"
rendering_path = 2
"#,
    );
    let forward = config_from_toml(
        r#"type = "AcaciaRendererAsset3D"
rendering_path = 0
"#,
    );
    let mut authored = world_with_baseline();
    apply_authored_pipeline(&mut authored, &deferred).expect("apply succeeds");
    let mut switched = world_with_baseline();
    for config in [&deferred, &forward, &deferred] {
        apply_authored_pipeline(&mut switched, config).expect("apply succeeds");
    }

    assert_eq!(enabled_ids(&switched), enabled_ids(&authored));
}
