use acacia_render::AcaciaRenderer;
use acacia_rendering_editor::viewport_world::app::build_editor_viewport_app;

#[test]
fn editor_viewport_renders_ui_after_2d_world_before_composite() {
    crate::initialize_editor_registry();
    let app = build_editor_viewport_app();
    let pipeline = app.world.get_resource::<AcaciaRenderer>().unwrap();
    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
    let pos = |id: &str| {
        ids.iter()
            .position(|feature_id| *feature_id == id)
            .unwrap_or_else(|| panic!("missing render feature {id} in {ids:?}"))
    };

    let sprites = pos("acacia::sprites");
    let world_ui = pos("acacia::ui_world_space");
    let camera_ui = pos("acacia::ui_screen_camera");
    let ui = pos("acacia::ui_overlay");
    let selection_outline = pos("acacia::selection_outline");
    let immediate_overlay = pos("acacia::immediate_overlay");

    #[cfg(feature = "acacia-rendering3d")]
    {
        let world_sprites = pos("acacia::world_sprites");
        let tonemap = pos("acacia::tonemap");
        let composite = pos("acacia::composite");
        let immediate_depth = pos("acacia::immediate_depth");

        assert!(
            world_sprites < tonemap,
            "the sprites a 3D view sees must draw among its meshes before tonemap, got {ids:?}"
        );
        assert!(
            tonemap < sprites,
            "a Camera2D's layer must draw into LDR after tonemap, got {ids:?}"
        );
        assert!(ui < composite, "composite must present after UI overlay, got {ids:?}");
        assert!(
            immediate_depth < tonemap,
            "depth-tested immediate draws must run before tonemapping, got {ids:?}"
        );
        assert!(
            composite < immediate_overlay,
            "immediate overlays must run after composite, got {ids:?}"
        );
    }
    #[cfg(all(feature = "acacia-post", not(feature = "acacia-rendering3d")))]
    {
        let tonemap = pos("acacia::tonemap");
        let composite = pos("acacia::composite");
        assert!(
            sprites < tonemap,
            "a 2D-only pipeline with post draws sprites into HDR before tonemap, got {ids:?}"
        );
        assert!(ui < composite, "composite must present after UI overlay, got {ids:?}");
        assert!(
            composite < selection_outline,
            "selection outline must run after composite, got {ids:?}"
        );
    }
    #[cfg(all(not(feature = "acacia-post"), not(feature = "acacia-rendering3d")))]
    {
        assert!(
            !ids.contains(&"acacia::tonemap") && !ids.contains(&"acacia::composite"),
            "a 2D-only pipeline without post must omit tonemap and composite, got {ids:?}"
        );
        assert!(
            sprites < selection_outline,
            "selection outline must run after 2D world content, got {ids:?}"
        );
        assert!(
            immediate_overlay < world_ui,
            "direct graph-output UI draws at AfterRendering after AfterComposite overlays, got {ids:?}"
        );
    }

    assert!(
        sprites < world_ui,
        "world-space UI must draw after 2D world content, got {ids:?}"
    );
    assert!(
        world_ui < camera_ui,
        "camera-space UI must draw after world-space UI, got {ids:?}"
    );
    assert!(
        sprites < camera_ui,
        "camera-space UI must draw after 2D world content, got {ids:?}"
    );
    assert!(
        camera_ui < ui,
        "overlay UI must draw after camera-space UI, got {ids:?}"
    );
    assert!(
        selection_outline < immediate_overlay,
        "immediate overlays must run after selection outline, got {ids:?}"
    );
    assert!(
        pipeline.validate().is_ok(),
        "editor viewport pipeline must satisfy every feature dependency"
    );
}

#[test]
fn editor_viewport_orders_ui_over_2d_world() {
    crate::initialize_editor_registry();
    let app = build_editor_viewport_app();

    let pipeline = app.world.get_resource::<AcaciaRenderer>().unwrap();
    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
    let pos = |id: &str| {
        ids.iter()
            .position(|feature_id| *feature_id == id)
            .unwrap_or_else(|| panic!("missing render feature {id} in {ids:?}"))
    };

    let sprites = pos("acacia::sprites");
    let ui = pos("acacia::ui_overlay");
    let immediate_overlay = pos("acacia::immediate_overlay");

    assert!(
        sprites < ui,
        "the UI overlay must draw over the 2D world content, got {ids:?}"
    );
    if ids.contains(&"acacia::composite") {
        let composite = pos("acacia::composite");
        assert!(
            ui < composite,
            "composite must present after the UI overlay, got {ids:?}"
        );
    } else {
        assert!(
            sprites < immediate_overlay && immediate_overlay < ui,
            "direct graph-output UI overlay draws at AfterRendering over sprites and overlays, got {ids:?}"
        );
    }
}
