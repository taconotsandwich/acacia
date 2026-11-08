#[test]
fn count_empty_pipeline() {
    let mut world = setup_empty();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_render_pipeline_get_feature_count(), 0);
    })
    .expect("no world is bound");
}

#[test]
fn count_populated_pipeline() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_render_pipeline_get_feature_count(), 2);
    })
    .expect("no world is bound");
}

#[test]
fn get_id_valid_index() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {
        let mut buf = [0u8; 64];
        let len =
            unsafe { acacia_render_pipeline_get_feature_id(0, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(len, 14);
        assert_eq!(&buf[..len as usize], b"acacia::opaque");
    })
    .expect("no world is bound");
}

#[test]
fn get_id_buffer_too_small() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {
        let mut buf = [0u8; 2];
        let len =
            unsafe { acacia_render_pipeline_get_feature_id(0, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(len, -14);
    })
    .expect("no world is bound");
}

#[test]
fn get_id_null_buffer() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {
        let len = unsafe { acacia_render_pipeline_get_feature_id(0, std::ptr::null_mut(), 0) };
        assert_eq!(len, -14);
    })
    .expect("no world is bound");
}

#[test]
fn get_id_out_of_range() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {
        let mut buf = [0u8; 64];
        let len =
            unsafe { acacia_render_pipeline_get_feature_id(5, buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(len, 0);
    })
    .expect("no world is bound");
}

#[test]
fn get_name_valid_index() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {
        let mut buf = [0u8; 64];
        let len = unsafe {
            acacia_render_pipeline_get_feature_name(0, buf.as_mut_ptr(), buf.len() as i32)
        };
        assert_eq!(&buf[..len as usize], b"Opaque Pass");
    })
    .expect("no world is bound");
}

#[test]
fn get_enabled_default_true() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_render_pipeline_get_feature_enabled(0), 1);
    })
    .expect("no world is bound");
}

#[test]
fn set_and_get_enabled_round_trip() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {
        let id = b"acacia::opaque";
        let status =
            unsafe { acacia_render_pipeline_set_feature_enabled(id.as_ptr(), id.len() as i32, 0) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_render_pipeline_get_feature_enabled(0), 0);

        let status =
            unsafe { acacia_render_pipeline_set_feature_enabled(id.as_ptr(), id.len() as i32, 1) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_render_pipeline_get_feature_enabled(0), 1);

        let status =
            unsafe { acacia_render_pipeline_set_feature_enabled(id.as_ptr(), id.len() as i32, 2) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn set_unknown_id_returns_invalid_argument() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {
        let id = b"nonexistent";
        let status =
            unsafe { acacia_render_pipeline_set_feature_enabled(id.as_ptr(), id.len() as i32, 0) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn set_null_ptr_returns_invalid_argument() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {
        let status = unsafe { acacia_render_pipeline_set_feature_enabled(std::ptr::null(), 5, 0) };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn all_getters_no_world_return_defaults() {
    assert_eq!(acacia_render_pipeline_get_feature_count(), 0);
    let mut buf = [0u8; 64];
    let len =
        unsafe { acacia_render_pipeline_get_feature_id(0, buf.as_mut_ptr(), buf.len() as i32) };
    assert_eq!(len, 0);
    let len =
        unsafe { acacia_render_pipeline_get_feature_name(0, buf.as_mut_ptr(), buf.len() as i32) };
    assert_eq!(len, 0);
    assert_eq!(acacia_render_pipeline_get_feature_enabled(0), 0);
}

#[test]
fn set_no_world_returns_internal_error() {
    let id = b"acacia::opaque";
    let status =
        unsafe { acacia_render_pipeline_set_feature_enabled(id.as_ptr(), id.len() as i32, 0) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
#[cfg(feature = "acacia-ui")]
fn apply_config_replaces_pipeline_order_and_enabled_state() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {
        let config = br#"type = "AcaciaRendererAsset3D"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true

[[features]]
id = "acacia::ui_overlay"
enabled = false

[[features]]
id = "acacia::composite"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::Ok);
        // The seeded "acacia::tonemap" TestFeature is config-expressible, so
        // the config's instance replaces it; "acacia::opaque" is outside the
        // config vocabulary and is carried over before the configured set, as
        // it came before every builtin feature.
        assert_eq!(acacia_render_pipeline_get_feature_count(), 5);
        assert_eq!(feature_id(0), "acacia::opaque");
        assert_eq!(feature_id(1), "acacia::opaque_unlit");
        assert_eq!(feature_id(2), "acacia::tonemap");
        assert_eq!(feature_id(3), "acacia::ui_overlay");
        assert_eq!(feature_id(4), "acacia::composite");
        assert_eq!(acacia_render_pipeline_get_feature_enabled(0), 1);
        assert_eq!(acacia_render_pipeline_get_feature_enabled(1), 1);
        assert_eq!(acacia_render_pipeline_get_feature_enabled(2), 1);
        assert_eq!(acacia_render_pipeline_get_feature_enabled(3), 0);
        assert_eq!(acacia_render_pipeline_get_feature_enabled(4), 1);
    })
    .expect("no world is bound");
}

#[cfg(feature = "acacia-rendering2d")]
#[test]
fn apply_config_accepts_2d_render_pipeline() {
    let mut world = setup_empty();
    enter_world(&mut world, |_| {
        let config = br#"type = "AcaciaRendererAsset2D"

[[features]]
id = "acacia::sprites"
enabled = true

[[features]]
id = "acacia::composite"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 2);
        assert_eq!(feature_id(0), "acacia::sprites");
        assert_eq!(feature_id(1), "acacia::composite");
    })
    .expect("no world is bound");
}

#[test]
fn apply_config_preserves_plugin_features_with_enabled_state() {
    let mut world = World::new();
    let mut pipeline = RenderPipeline::new();
    // Plugin-registered features the config vocabulary cannot express
    // (registered the way TerrainRenderPlugin3D does), interleaved with a
    // config-expressible feature that the apply must replace, not double.
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::terrain_gbuffer",
        display_name: "Terrain GBuffer",
    }));
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::sky",
        display_name: "Old Skybox",
    }));
    pipeline.add_feature_enabled(
        Box::new(TestFeature {
            id: "acacia::terrain_debug_lod",
            display_name: "Terrain Debug LOD",
        }),
        false,
    );
    // Full replacement drops an omitted native feature while carrying
    // the plugin-only terrain passes with their enabled state.
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::world_sprites",
        display_name: "World Sprites",
    }));
    world.insert_resource(pipeline);
    world.insert_resource(populated_registry());
    enter_world(&mut world, |_| {
        let config = br#"type = "AcaciaRendererAsset3D"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::sky"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true

[[features]]
id = "acacia::composite"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 6);
        // Carried-over plugin features land after the builtin feature they
        // followed, with their enabled state.
        assert_eq!(feature_id(0), "acacia::terrain_gbuffer");
        assert_eq!(feature_id(1), "acacia::opaque_unlit");
        assert_eq!(feature_id(2), "acacia::sky");
        assert_eq!(feature_id(3), "acacia::terrain_debug_lod");
        assert_eq!(feature_id(4), "acacia::tonemap");
        assert_eq!(feature_id(5), "acacia::composite");
        assert_eq!(acacia_render_pipeline_get_feature_enabled(0), 1);
        assert_eq!(acacia_render_pipeline_get_feature_enabled(3), 0);
    })
    .expect("no world is bound");
}

#[test]
fn apply_config_accepts_feature_settings() {
    let mut world = setup_empty();
    enter_world(&mut world, |_| {
        let config = br#"type = "AcaciaRendererAsset3D"

[[features]]
id = "acacia::shadow_csm"
enabled = true
settings = { atlas_size = 2048, cascade_count = 2, max_distance = 250.0 }

[[features]]
id = "acacia::light_clusters"
enabled = true
settings = { tile_size = 16, cluster_count_z = 12, max_lights_per_cluster = 32 }

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
settings = { contrast = 0.9 }

[[features]]
id = "acacia::composite"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 5);
        assert_eq!(feature_id(0), "acacia::shadow_csm");
        assert_eq!(feature_id(1), "acacia::light_clusters");
        assert_eq!(feature_id(2), "acacia::opaque_unlit");
        assert_eq!(feature_id(3), "acacia::tonemap");
        assert_eq!(feature_id(4), "acacia::composite");
    })
    .expect("no world is bound");
}

#[test]
fn apply_config_accepts_native_post_feature_settings() {
    let mut world = setup_empty();
    enter_world(&mut world, |_| {

        let config = br#"type = "AcaciaRendererAsset3D"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::bloom"
enabled = true
settings = { threshold = 1.25, intensity = 0.9, scatter = 0.35, max_iterations = 5 }

[[features]]
id = "acacia::color_grading"
enabled = true
settings = { mode = 1, post_exposure = 0.5, contrast = 1.1, saturation = 0.8, temperature = -0.2, tint = 0.1 }

[[features]]
id = "acacia::tonemap"
enabled = true

[[features]]
id = "acacia::anti_aliasing"
enabled = true
settings = { mode = 1, quality = 4, sharpness = 0.6 }

[[features]]
id = "acacia::composite"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 6);
        assert_eq!(feature_id(0), "acacia::opaque_unlit");
        assert_eq!(feature_id(1), "acacia::bloom");
        assert_eq!(feature_id(2), "acacia::color_grading");
        assert_eq!(feature_id(3), "acacia::tonemap");
        assert_eq!(feature_id(4), "acacia::anti_aliasing");
        assert_eq!(feature_id(5), "acacia::composite");

    })
    .expect("no world is bound");
}

#[test]
fn apply_config_accepts_native_decal_feature() {
    let mut world = setup_empty();
    enter_world(&mut world, |_| {
        let config = br#"type = "AcaciaRendererAsset3D"

[[features]]
id = "acacia::gbuffer"
enabled = true

[[features]]
id = "acacia::depth_copy"
enabled = true

[[features]]
id = "acacia::decals"
enabled = true

[[features]]
id = "acacia::deferred_lighting"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true

[[features]]
id = "acacia::composite"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 6);
        assert_eq!(feature_id(0), "acacia::gbuffer");
        assert_eq!(feature_id(1), "acacia::depth_copy");
        assert_eq!(feature_id(2), "acacia::decals");
        assert_eq!(feature_id(3), "acacia::deferred_lighting");
    })
    .expect("no world is bound");
}

#[test]
fn apply_config_rejects_ssao_after_deferred_lighting() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {
        let config = br#"type = "AcaciaRendererAsset3D"

[[features]]
id = "acacia::gbuffer"
enabled = true

[[features]]
id = "acacia::depth_copy"
enabled = true

[[features]]
id = "acacia::deferred_lighting"
enabled = true

[[features]]
id = "acacia::ssao"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 2);
        assert_eq!(feature_id(0), "acacia::opaque");
    })
    .expect("no world is bound");
}

#[test]
fn apply_config_accepts_native_indirect_draw_feature() {
    let mut world = setup_empty();
    enter_world(&mut world, |_| {
        let config = br#"type = "AcaciaRendererAsset3D"

[[features]]
id = "acacia::indirect_draw"
enabled = true
settings = { max_draws = 512, compact_draws = true }

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true

[[features]]
id = "acacia::composite"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 4);
        assert_eq!(feature_id(0), "acacia::indirect_draw");
        assert_eq!(feature_id(1), "acacia::opaque_unlit");
    })
    .expect("no world is bound");
}

#[test]
fn apply_config_accepts_light_clusters_feature_order() {
    let mut world = setup_empty();
    enter_world(&mut world, |_| {
        let config = br#"type = "AcaciaRendererAsset3D"

[[features]]
id = "acacia::light_clusters"
enabled = true
settings = { tile_size = 16, cluster_count_z = 12, max_lights_per_cluster = 32 }

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_render_pipeline_get_feature_count(), 3);
        assert_eq!(feature_id(0), "acacia::light_clusters");
    })
    .expect("no world is bound");
}

#[test]
fn apply_config_rejects_light_clusters_after_opaque() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {
        let config = br#"type = "AcaciaRendererAsset3D"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::light_clusters"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };

        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(feature_id(0), "acacia::opaque");
    })
    .expect("no world is bound");
}

#[test]
fn apply_config_rejects_target_only_post_modes() {
    let mut world = setup_populated();
    enter_world(&mut world, |_| {
        let config = br#"type = "AcaciaRendererAsset3D"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::color_grading"
enabled = true
settings = { mode = 2 }

[[features]]
id = "acacia::tonemap"
enabled = true
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(feature_id(0), "acacia::opaque");

        let config = br#"type = "AcaciaRendererAsset3D"

[[features]]
id = "acacia::opaque_unlit"
enabled = true

[[features]]
id = "acacia::tonemap"
enabled = true

[[features]]
id = "acacia::anti_aliasing"
enabled = true
settings = { mode = 2 }
"#;

        let status =
            unsafe { acacia_render_pipeline_apply_config(config.as_ptr(), config.len() as i32) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(feature_id(0), "acacia::opaque");
    })
    .expect("no world is bound");
}
