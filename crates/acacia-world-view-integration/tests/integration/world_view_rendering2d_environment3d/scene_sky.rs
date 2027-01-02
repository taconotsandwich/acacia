use acacia_editor_host::viewport_contract::ViewportViewMode;
use acacia_environment::SkyCubemap;
use acacia_render3d::ExposureSettings;
use acacia_render3d::Skybox;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::scene_sky::face;
use acacia_rendering_editor::viewport::test_support::scene_sky::render_settled;

const SKY_FACE: [u8; 4] = [0, 255, 0, 255];
const SKY_CHANNEL_TOLERANCE: u8 = 48;

fn sky_pixels(frame: &[u8]) -> usize {
    frame
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|[red, green, blue, _]| {
            red.abs_diff(SKY_FACE[0]) <= SKY_CHANNEL_TOLERANCE
                && green.abs_diff(SKY_FACE[1]) <= SKY_CHANNEL_TOLERANCE
                && blue.abs_diff(SKY_FACE[2]) <= SKY_CHANNEL_TOLERANCE
        })
        .count()
}

#[test]
fn the_scene_view_draws_the_scenes_cubemap_sky() {
    crate::initialize_editor_registry();
    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut r = ViewportRenderer::new_with_gpu(64, 64, gpu);
    let without_sky = render_settled(&mut r);
    assert_eq!(sky_pixels(&without_sky), 0, "the editor clear is not sky-colored");

    let green = acacia_core::AssetRef::new(face(&r, SKY_FACE));
    // A texel of one leaves the default exposure at one.
    let exposure = ExposureSettings::default();
    let sky = SkyCubemap::default()
        .with_positive_x(green)
        .with_negative_x(green)
        .with_positive_y(green)
        .with_negative_y(green)
        .with_positive_z(green)
        .with_negative_z(green)
        .with_luminance(1.0 / exposure.exposure_multiplier_at(exposure.ev100))
        .unwrap()
        .with_rotation(0.0)
        .unwrap();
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
        sky_pixels(&with_sky) > pixels / 2,
        "the sky fills the frame behind the grid: {} of {pixels} pixels match sky",
        sky_pixels(&with_sky)
    );

    r.set_view_mode(ViewportViewMode::D2);
    let flat = render_settled(&mut r);
    assert_eq!(sky_pixels(&flat), 0, "the 2D view keeps the editor clear");
}
