use acacia_render::RenderPipeline;
use acacia_rendering_editor::viewport_world::app::build_editor_viewport_app;

#[test]
fn editor_viewport_renders_ui_after_2d_world_before_composite() {
    let app = build_editor_viewport_app();
    let pipeline = app.world.get_resource::<RenderPipeline>().unwrap();
    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
    let pos = |id: &str| {
        ids.iter()
            .position(|feature_id| *feature_id == id)
            .unwrap_or_else(|| panic!("missing render feature {id} in {ids:?}"))
    };

    let world_sprites = pos("acacia::world_sprites");
    let tonemap = pos("acacia::tonemap");
    let sprites = pos("acacia::sprites");
    let world_ui = pos("acacia::ui_world_space");
    let camera_ui = pos("acacia::ui_screen_camera");
    let ui = pos("acacia::ui_overlay");
    let composite = pos("acacia::composite");
    let immediate_depth = pos("acacia::immediate_depth");
    let immediate_overlay = pos("acacia::immediate_overlay");

    assert!(
        world_sprites < tonemap,
        "the sprites a 3D view sees must draw among its meshes before tonemap, got {ids:?}"
    );
    assert!(
        tonemap < sprites,
        "a Camera2D's layer must draw into LDR after tonemap, got {ids:?}"
    );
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
        ui < composite,
        "composite must present after UI overlay, got {ids:?}"
    );
    assert!(
        immediate_depth < tonemap,
        "depth-tested immediate draws must run before tonemapping, got {ids:?}"
    );
    assert!(
        composite < immediate_overlay,
        "immediate overlays must run after composite, got {ids:?}"
    );
    assert!(
        pipeline.validate().is_ok(),
        "editor viewport pipeline must satisfy every feature dependency"
    );
}

#[test]
fn editor_viewport_orders_ui_over_2d_world() {
    let app = build_editor_viewport_app();

    let pipeline = app.world.get_resource::<RenderPipeline>().unwrap();
    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
    let pos = |id: &str| {
        ids.iter()
            .position(|feature_id| *feature_id == id)
            .unwrap_or_else(|| panic!("missing render feature {id} in {ids:?}"))
    };

    let sprites = pos("acacia::sprites");
    let ui = pos("acacia::ui_overlay");
    let composite = pos("acacia::composite");

    assert!(
        sprites < ui,
        "the UI overlay must draw over the 2D world content, got {ids:?}"
    );
    assert!(
        ui < composite,
        "composite must present after the UI overlay, got {ids:?}"
    );
}

mod canvas_picking;
mod capture;
mod display_and_camera;
mod scene_view_2d;
mod scene_view_picking;
mod stages;
