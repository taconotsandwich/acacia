use acacia_editor_host::viewport_contract::ViewportViewMode;
use acacia_environment::SkyCubemap;
use acacia_render3d::ExposureSettings;
use acacia_render3d::Skybox;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::scene_sky::face;
use acacia_rendering_editor::viewport::test_support::scene_sky::green_pixels;
use acacia_rendering_editor::viewport::test_support::scene_sky::render_settled;

#[test]
fn the_scene_view_draws_the_scenes_cubemap_sky() {
    crate::initialize_editor_registry();
    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut r = ViewportRenderer::new_with_gpu(64, 64, gpu);
    let without_sky = render_settled(&mut r);
    assert_eq!(
        green_pixels(&without_sky),
        0,
        "the editor clear is not green"
    );

    let green = face(&r, [0, 255, 0, 255]);
    // A texel of one leaves the default exposure at one.
    let exposure = ExposureSettings::default();
    let sky = SkyCubemap {
        positive_x: green,
        negative_x: green,
        positive_y: green,
        negative_y: green,
        positive_z: green,
        negative_z: green,
        luminance: 1.0 / exposure.exposure_multiplier_at(exposure.ev100),
        rotation: 0.0,
    };
    let entity = r.app.world.spawn();
    r.app.world.add_component(entity, sky);

    r.render();
    assert!(
        r.app.world.is_active_in_hierarchy(entity),
        "the authored sky entity is active"
    );
    assert!(
        r.app
            .world
            .get_resource::<Skybox>()
            .is_some_and(|skybox| skybox.enabled),
        "the authored cubemap sky is loaded before capture"
    );

    let with_sky = render_settled(&mut r);
    let pixels = with_sky.len() / 4;
    assert!(
        green_pixels(&with_sky) > pixels / 2,
        "the sky fills the frame behind the grid: {} of {pixels} pixels are green",
        green_pixels(&with_sky)
    );

    r.set_view_mode(ViewportViewMode::D2);
    let flat = render_settled(&mut r);
    assert_eq!(green_pixels(&flat), 0, "the 2D view keeps the editor clear");
}
