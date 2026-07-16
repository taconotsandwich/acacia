use acacia_ecs::GlobalTransform3D;
use acacia_gpu::TextureStore;
use acacia_render::light::PointLight;
use glam::{Quat, Vec3};

use super::*;

fn at_origin() -> GlobalTransform3D {
    GlobalTransform3D {
        position: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    }
}

#[test]
fn live_presentation_wraps_the_frame_target_without_starting_a_readback() {
    let mut renderer = ViewportRenderer::new(32, 16);
    if !renderer.gpu_ready() {
        return;
    }

    let frame = renderer
        .render_presented()
        .expect("a GPU-backed viewport should produce a presentation image");

    assert!(!renderer.has_pending_readback());
    assert_eq!(frame.image.size().width, 32);
    assert_eq!(frame.image.size().height, 16);
    let texture = frame
        .image
        .to_wgpu_28_texture()
        .expect("the live viewport image must retain the wgpu texture");
    assert!(texture
        .usage()
        .contains(wgpu::TextureUsages::RENDER_ATTACHMENT));
    assert!(texture
        .usage()
        .contains(wgpu::TextureUsages::TEXTURE_BINDING));
}

#[test]
fn resize_releases_the_store_owner_but_keeps_the_presented_texture_alive() {
    let mut renderer = ViewportRenderer::new(40, 20);
    if !renderer.gpu_ready() {
        return;
    }
    let old_handle = renderer.target.texture;
    let old_frame = renderer
        .direct_presentation()
        .expect("the initial frame target should be importable");
    let old_texture = old_frame
        .image
        .to_wgpu_28_texture()
        .expect("the presentation should own a texture clone");

    renderer.resize(80, 30);

    let textures = renderer
        .app
        .world
        .get_resource::<TextureStore>()
        .expect("the viewport owns a texture store");
    assert!(textures.texture(old_handle).is_err());
    assert_eq!(old_texture.width(), 40);
    assert_eq!(old_texture.height(), 20);
    let _old_view = old_texture.create_view(&wgpu::TextureViewDescriptor::default());

    let resized = renderer
        .direct_presentation()
        .expect("the resized frame target should be importable");
    assert_eq!(resized.image.size().width, 80);
    assert_eq!(resized.image.size().height, 30);
}

#[test]
fn authoring_guides_are_emitted_as_a_transparent_overlay() {
    let mut renderer = ViewportRenderer::new(64, 64);
    let light = renderer.app.world.spawn();
    renderer.app.world.add_component(light, at_origin());
    renderer
        .app
        .world
        .add_component(light, PointLight::default());

    let overlay = renderer.authoring_overlay_frame();

    assert!(overlay.chunks_exact(4).any(|pixel| pixel[3] != 0));
    assert!(overlay.chunks_exact(4).any(|pixel| pixel[3] == 0));
}
