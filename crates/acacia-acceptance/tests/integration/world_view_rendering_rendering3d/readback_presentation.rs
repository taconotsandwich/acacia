use acacia_ecs::GlobalTransform3D;
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_editor_host::viewport_contract::{Presentation, PublishedSurface};
use acacia_gpu::TextureStore;
use acacia_light3d::PointLight3D;
use acacia_rendering_editor::viewport::{ViewportRenderer, gpu_ready_or_skip};
use glam::{Quat, Vec3};

fn at_origin() -> GlobalTransform3D {
    GlobalTransform3D {
        position: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    }
}

#[test]
fn authoring_guides_are_emitted_as_a_transparent_overlay() {
    crate::initialize_editor_registry();
    let mut renderer = ViewportRenderer::new(64, 64);
    let light = renderer.app_mut().world.spawn();
    renderer.app_mut().world.add_component(light, at_origin());
    renderer
        .app_mut()
        .world
        .add_component(light, PointLight3D::default());

    let overlay = renderer
        .authoring_overlay()
        .expect("a light guide should draw an authoring overlay")
        .pixels;

    assert!(overlay.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0));
    assert!(overlay.as_chunks::<4>().0.iter().any(|pixel| pixel[3] == 0));
}

fn presented(renderer: &mut ViewportRenderer) -> Option<PublishedSurface> {
    match renderer.present(ViewportSurfaceKind::EditorWorld) {
        Presentation::Published(surface) => Some(surface),
        Presentation::Busy | Presentation::Unavailable => None,
    }
}

#[test]
fn device_loss_keeps_the_last_presented_frame_shown_instead_of_black() {
    crate::initialize_editor_registry();
    let mut renderer = ViewportRenderer::new(2, 1);
    if !gpu_ready_or_skip(renderer.gpu_ready()) {
        return;
    }
    presented(&mut renderer).expect("a GPU-backed viewport presents a frame");
    let shown = renderer
        .published_frames()
        .consumer()
        .expect("the viewport published its frames");
    let before = shown.latest().expect("the presented frame is shown");

    assert!(!renderer.apply_device_loss(false));
    assert!(renderer.gpu_ready());
    assert!(renderer.apply_device_loss(true));

    assert!(
        presented(&mut renderer).is_none(),
        "a lost device publishes no frame in place of the shown one"
    );
    let after = shown
        .latest()
        .expect("the frame presented before the loss stays shown");
    assert_eq!(
        (after.generation, after.width, after.height),
        (before.generation, 2, 1)
    );
    assert!(!renderer.has_pending_readback());
    assert!(!renderer.gpu_ready());
}

#[test]
fn resize_releases_the_store_owner_but_keeps_external_rhi_clones_alive() {
    crate::initialize_editor_registry();
    let mut renderer = ViewportRenderer::new(40, 20);
    if !gpu_ready_or_skip(renderer.gpu_ready()) {
        return;
    }
    let old_handle = renderer.target_texture();
    let old_texture = renderer
        .app_mut()
        .world
        .get_resource::<TextureStore>()
        .expect("the viewport owns a texture store")
        .texture(old_handle)
        .expect("the initial frame target should be live")
        .clone();

    renderer.resize(80, 30);

    let textures = renderer
        .app_mut()
        .world
        .get_resource::<TextureStore>()
        .expect("the viewport owns a texture store");
    assert!(textures.texture(old_handle).is_err());
    assert_eq!(old_texture.width(), 40);
    assert_eq!(old_texture.height(), 20);
    let _old_view = old_texture.create_view(&acacia_gpu::api::TextureViewDescriptor::default());
    drop(textures);

    let resized = presented(&mut renderer).expect("the resized viewport should present a frame");
    let frame = renderer
        .published_frames()
        .consumer()
        .and_then(|frames| frames.latest())
        .expect("the resized frame is shown");
    assert_eq!((resized.width, resized.height), (80, 30));
    assert_eq!((frame.width, frame.height), (80, 30));
}
