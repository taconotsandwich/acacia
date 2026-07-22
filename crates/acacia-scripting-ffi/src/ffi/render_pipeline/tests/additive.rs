// --- Additive startup-merge tests --------------------------------------

/// Build a realistic plugin-assembled deferred baseline, including a
/// plugin-only feature (`acacia::lit_gpu_cull`) the builtin factory does not
/// know, to prove the merge preserves it untouched. Mirrors the runtime
/// order: shadow, gbuffer, deferred_lighting, <plugin-only cull>, opaque,
/// skybox, tonemap, optional ui_overlay, composite.
fn baseline_deferred_pipeline() -> RenderPipeline {
    let mut pipeline = RenderPipeline::new();
    for id in [
        "acacia::shadow_csm",
        "acacia::gbuffer",
        "acacia::deferred_lighting",
    ] {
        pipeline.add_feature(builtin_feature(id, &acacia_binary::Table::new()).unwrap());
    }
    // Plugin-only feature: not authorable, must survive the merge in place.
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::lit_gpu_cull",
        display_name: "Lit GPU Cull",
    }));
    for id in ["acacia::opaque_unlit", "acacia::skybox", "acacia::tonemap"] {
        pipeline.add_feature(builtin_feature(id, &acacia_binary::Table::new()).unwrap());
    }
    #[cfg(feature = "acacia-ui")]
    pipeline.add_feature(builtin_feature("acacia::ui_overlay", &acacia_binary::Table::new()).unwrap());
    pipeline.add_feature(builtin_feature("acacia::composite", &acacia_binary::Table::new()).unwrap());
    pipeline
}

fn pipeline_ids(world: &mut World) -> Vec<String> {
    set_world_ptr(world as *mut World);
    let count = acacia_render_pipeline_get_feature_count();
    let ids = (0..count).map(feature_id).collect();
    clear_world_ptr();
    ids
}

fn world_with_baseline() -> World {
    clear_world_ptr();
    let mut world = World::new();
    world.insert_resource(baseline_deferred_pipeline());
    world
}

#[test]
fn additive_no_features_is_noop() {
    let mut world = world_with_baseline();
    let before = pipeline_ids(&mut world);

    set_world_ptr(&mut world as *mut World);
    let config = br#"type = "AcaciaRenderer3DAsset""#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    clear_world_ptr();

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(pipeline_ids(&mut world), before);
}

#[test]
fn additive_inserts_absent_bloom_before_tonemap() {
    let mut world = world_with_baseline();

    set_world_ptr(&mut world as *mut World);
    let config = br#"type = "AcaciaRenderer3DAsset"
rendering_path = 2

[[features]]
id = "acacia::bloom"
enabled = true
settings = { threshold = 1.0, intensity = 0.8, scatter = 0.7, max_iterations = 6 }
"#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    clear_world_ptr();

    assert_eq!(status, StatusCode::Ok);
    let ids = pipeline_ids(&mut world);
    let bloom = ids.iter().position(|id| id == "acacia::bloom").unwrap();
    let tonemap = ids.iter().position(|id| id == "acacia::tonemap").unwrap();
    let skybox = ids.iter().position(|id| id == "acacia::skybox").unwrap();
    // Inserted directly before tonemap, after skybox -- its canonical home.
    assert!(skybox < bloom, "bloom must follow skybox");
    assert!(bloom < tonemap, "bloom must precede tonemap");
    assert_eq!(
        bloom + 1,
        tonemap,
        "bloom must sit immediately before tonemap"
    );
}

#[test]
fn additive_preserves_plugin_features_and_order() {
    let mut world = world_with_baseline();
    let before = pipeline_ids(&mut world);

    set_world_ptr(&mut world as *mut World);
    let config = br#"type = "AcaciaRenderer3DAsset"
rendering_path = 2

[[features]]
id = "acacia::bloom"
enabled = true
"#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    clear_world_ptr();
    assert_eq!(status, StatusCode::Ok);

    let after = pipeline_ids(&mut world);
    // Every baseline feature is still present, and the plugin-only feature
    // keeps its relative position among the others.
    for id in &before {
        assert!(after.contains(id), "baseline feature {id} dropped");
    }
    let cull_after = after
        .iter()
        .position(|id| id == "acacia::lit_gpu_cull")
        .unwrap();
    let dl_after = after
        .iter()
        .position(|id| id == "acacia::deferred_lighting")
        .unwrap();
    let opaque_after = after
        .iter()
        .position(|id| id == "acacia::opaque_unlit")
        .unwrap();
    assert!(dl_after < cull_after && cull_after < opaque_after);
}

#[test]
fn additive_replaces_present_feature_in_place_with_authored_config() {
    let mut world = world_with_baseline();
    let before = pipeline_ids(&mut world);
    let shadow_index = before
        .iter()
        .position(|id| id == "acacia::shadow_csm")
        .unwrap();

    set_world_ptr(&mut world as *mut World);
    // Re-author the already-present shadow_csm feature with explicit settings
    // and disable it. shadow_csm produces no slot another feature requires, so
    // the authored disable is valid; the merge must replace it in place.
    let config = br#"type = "AcaciaRenderer3DAsset"
rendering_path = 2

[[features]]
id = "acacia::shadow_csm"
enabled = false
settings = { atlas_size = 4096, cascade_count = 3, quality = 2 }
"#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    clear_world_ptr();
    assert_eq!(status, StatusCode::Ok);

    let after = pipeline_ids(&mut world);
    // Same length (no insert), same position for shadow_csm (replaced in place).
    assert_eq!(after.len(), before.len());
    assert_eq!(
        after.iter().position(|id| id == "acacia::shadow_csm"),
        Some(shadow_index)
    );
    // Authored enabled=false won.
    set_world_ptr(&mut world as *mut World);
    let enabled = acacia_render_pipeline_get_feature_enabled(shadow_index as i32);
    clear_world_ptr();
    assert_eq!(enabled, 0);
}

#[test]
fn additive_replacement_does_not_cross_plugin_only_feature() {
    let mut world = world_with_baseline();

    set_world_ptr(&mut world as *mut World);
    let config = br#"type = "AcaciaRenderer3DAsset"
rendering_path = 2

[[features]]
id = "acacia::deferred_lighting"
enabled = true
"#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    clear_world_ptr();
    assert_eq!(status, StatusCode::Ok);

    let after = pipeline_ids(&mut world);
    let deferred = after
        .iter()
        .position(|id| id == "acacia::deferred_lighting")
        .unwrap();
    let cull = after
        .iter()
        .position(|id| id == "acacia::lit_gpu_cull")
        .unwrap();
    assert!(
        deferred < cull,
        "replacement must not cross plugin-only features: {after:?}"
    );
}

#[test]
fn additive_unknown_feature_id_is_loud_error() {
    let mut world = world_with_baseline();
    let before = pipeline_ids(&mut world);

    set_world_ptr(&mut world as *mut World);
    let config = br#"type = "AcaciaRenderer3DAsset"
rendering_path = 2

[[features]]
id = "acacia::not_a_real_feature"
enabled = true
"#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    clear_world_ptr();

    assert_eq!(status, StatusCode::InvalidArgument);
    // Baseline untouched (planning failed before any mutation).
    assert_eq!(pipeline_ids(&mut world), before);
}

#[test]
fn additive_removed_volumetric_feature_is_loud_error() {
    let mut world = world_with_baseline();
    let before = pipeline_ids(&mut world);

    set_world_ptr(&mut world as *mut World);
    let config = br#"type = "AcaciaRenderer3DAsset"
rendering_path = 2

[[features]]
id = "acacia::volumetric"
enabled = true
"#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    clear_world_ptr();

    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(pipeline_ids(&mut world), before);
}

#[test]
fn additive_inserts_advanced_features_in_canonical_order() {
    let mut world = world_with_baseline();

    set_world_ptr(&mut world as *mut World);
    let config = br#"type = "AcaciaRenderer3DAsset"
rendering_path = 2

[[features]]
id = "acacia::depth_copy"
enabled = true

[[features]]
id = "acacia::decals"
enabled = true

[[features]]
id = "acacia::ssao"
enabled = true

[[features]]
id = "acacia::ssr"
enabled = true
"#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    clear_world_ptr();

    assert_eq!(status, StatusCode::Ok);
    let ids = pipeline_ids(&mut world);
    let position = |id: &str| {
        ids.iter()
            .position(|candidate| candidate == id)
            .unwrap_or_else(|| panic!("{id} missing from {ids:?}"))
    };
    assert!(position("acacia::gbuffer") < position("acacia::depth_copy"));
    assert!(position("acacia::depth_copy") < position("acacia::decals"));
    assert!(position("acacia::decals") < position("acacia::ssao"));
    assert!(position("acacia::ssao") < position("acacia::deferred_lighting"));
    assert!(position("acacia::deferred_lighting") < position("acacia::ssr"));
    assert!(position("acacia::ssr") < position("acacia::tonemap"));
}

#[test]
fn additive_rendering_path_mismatch_is_loud_error() {
    let mut world = world_with_baseline();
    let before = pipeline_ids(&mut world);

    set_world_ptr(&mut world as *mut World);
    // Baseline is deferred; authoring Forward (0) is a loud mismatch.
    let config = br#"type = "AcaciaRenderer3DAsset"
rendering_path = 0

[[features]]
id = "acacia::bloom"
enabled = true
"#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    clear_world_ptr();

    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(pipeline_ids(&mut world), before);
}

#[test]
fn additive_matching_deferred_path_is_accepted() {
    let mut world = world_with_baseline();

    set_world_ptr(&mut world as *mut World);
    let config = br#"type = "AcaciaRenderer3DAsset"
rendering_path = 2
"#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    clear_world_ptr();

    assert_eq!(status, StatusCode::Ok);
}

#[cfg(all(feature = "acacia-render2d", feature = "acacia-ui"))]
#[test]
fn additive_2d_renderer_places_composite_before_swapchain_overlay() {
    clear_world_ptr();
    let mut world = World::new();
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(acacia_render2d::Render2DFeature::with_target(
        "ldr",
    )));
    pipeline.add_feature(Box::new(acacia_ui_paint::UiOverlayTargetFeature::new(
        acacia_render::FRAME_TARGET_GRAPH_OUTPUT,
    )));
    world.insert_resource(pipeline);

    set_world_ptr(&mut world as *mut World);
    let config = br#"type = "AcaciaRenderer2DAsset"

[[features]]
id = "acacia::render2d"
enabled = true

[[features]]
id = "acacia::ui_overlay"
enabled = true

[[features]]
id = "acacia::composite"
enabled = true
"#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    clear_world_ptr();

    assert_eq!(status, StatusCode::Ok);
    let info = world
        .get_resource::<RenderPipeline>()
        .unwrap()
        .feature_info();
    let ids = info.iter().map(|feature| feature.id).collect::<Vec<_>>();
    assert_eq!(
        ids,
        vec![
            "acacia::render2d",
            "acacia::composite",
            "acacia::ui_overlay"
        ]
    );
    let overlay = info
        .iter()
        .find(|feature| feature.id == "acacia::ui_overlay")
        .unwrap();
    assert!(overlay
        .requires
        .contains(&PipelineSlot::Color("swapchain".into())));
}

#[cfg(all(feature = "acacia-render2d", feature = "acacia-ui"))]
#[test]
fn additive_2d_renderer_reorders_present_composite_before_swapchain_overlay() {
    clear_world_ptr();
    let mut world = World::new();
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(acacia_render2d::Render2DFeature::with_target(
        "ldr",
    )));
    pipeline.add_feature(Box::new(acacia_ui_paint::UiOverlayTargetFeature::new(
        acacia_render::FRAME_TARGET_GRAPH_OUTPUT,
    )));
    pipeline.add_feature(Box::new(acacia_material::CompositeFeature));
    world.insert_resource(pipeline);

    set_world_ptr(&mut world as *mut World);
    let config = br#"type = "AcaciaRenderer2DAsset"

[[features]]
id = "acacia::render2d"
enabled = true

[[features]]
id = "acacia::composite"
enabled = true

[[features]]
id = "acacia::ui_overlay"
enabled = true
"#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    clear_world_ptr();

    assert_eq!(status, StatusCode::Ok);
    let info = world
        .get_resource::<RenderPipeline>()
        .unwrap()
        .feature_info();
    let ids = info.iter().map(|feature| feature.id).collect::<Vec<_>>();
    assert_eq!(
        ids,
        vec![
            "acacia::render2d",
            "acacia::composite",
            "acacia::ui_overlay"
        ]
    );
}

#[test]
fn additive_no_world_returns_internal_error() {
    clear_world_ptr();
    let config = br#"type = "AcaciaRenderer3DAsset""#;
    let status = unsafe {
        acacia_render_pipeline_apply_config_additive(config.as_ptr(), config.len() as i32)
    };
    assert_eq!(status, StatusCode::InternalError);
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
