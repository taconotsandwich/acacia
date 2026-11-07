//! The scene view draws the sky the scene authors.

use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_environment::SkyCubemap;
use acacia_image::{ATEX_MAGIC, ATEX_V1, ImageFormat, Texture};
use acacia_loader::AssetServer;
use acacia_render3d::{ExposureSettings, Skybox};

use super::*;

/// A one-texel cubemap face of `rgba`, loaded the way an imported texture is.
fn face(r: &ViewportRenderer, rgba: [u8; 4]) -> AssetId {
    let mut atex = ATEX_MAGIC.to_vec();
    for word in [ATEX_V1, 1, 1, ImageFormat::Rgba8.stable_id(), 1, 4] {
        atex.extend_from_slice(&word.to_le_bytes());
    }
    atex.extend_from_slice(&rgba);
    let id = AssetId::new();
    let face = r
        .app
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<Texture>(id, &atex);
    assert!(face.get().is_some(), "the face loads");
    id
}

fn render_settled(r: &mut ViewportRenderer) -> Vec<u8> {
    r.capture_frame(
        ViewportSurfaceKind::EditorWorld,
        crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
    )
    .expect("capture a current viewport frame")
}

fn green_pixels(frame: &[u8]) -> usize {
    frame
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|[red, green, blue, _]| {
            *green > 96 && *green > red.saturating_add(48) && *green > blue.saturating_add(48)
        })
        .count()
}

#[test]
fn the_scene_view_draws_the_scenes_cubemap_sky() {
    let Some(gpu) = crate::viewport_world::shared_test_gpu() else {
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
