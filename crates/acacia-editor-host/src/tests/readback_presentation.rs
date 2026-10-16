use crate::viewport::ViewportRenderer;
use acacia_ecs::GlobalTransform3D;
use acacia_editor::viewport::{
    ViewportFrameRetention, ViewportOverlayPlane, ViewportPayloadRoute, ViewportPixelFormat,
    ViewportRowStride, ViewportSurfaceKind, ViewportTextureId,
};
use acacia_gpu::TextureStore;
use acacia_light3d::PointLight3D;
use glam::{Quat, Vec3};

use crate::viewport::gpu_ready_or_skip;

fn render_presented(renderer: &mut ViewportRenderer) -> Option<super::ViewportReadbackFrame> {
    super::capture_presentation(renderer, Some(ViewportSurfaceKind::EditorWorld))
}

fn at_origin() -> GlobalTransform3D {
    GlobalTransform3D {
        position: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    }
}

#[test]
fn live_presentation_is_one_cpu_readback_not_an_imported_gpu_texture() {
    let mut renderer = ViewportRenderer::new(32, 16);
    if !gpu_ready_or_skip(renderer.gpu_ready()) {
        return;
    }

    let before = renderer.debug_stats();
    let frame = render_presented(&mut renderer)
        .expect("a GPU-backed viewport should produce a presentation image");
    let after = renderer.debug_stats();

    assert!(!before.readback_pending);
    assert_eq!(after.completed_readbacks, before.completed_readbacks);
    assert!(after.readback_pending);
    assert_eq!(frame.surface.width, 32);
    assert_eq!(frame.surface.height, 16);
    assert_eq!(frame.pixels, renderer.last_frame());
    assert_eq!(frame.surface.kind, ViewportSurfaceKind::EditorWorld);
    assert_eq!(
        frame.surface.source_texture_id,
        ViewportTextureId::new(renderer.target_texture().to_bits())
    );
    assert_eq!((frame.surface.width, frame.surface.height), (32, 16));
    assert_eq!(frame.surface.scale_factor, 1.0);
    assert_eq!(frame.surface.pixel_format, ViewportPixelFormat::Rgba8);
    assert_eq!(
        frame.surface.row_stride,
        ViewportRowStride::PaddedReadbackDepaddedToTight
    );
    assert!(frame.surface.readiness.readback_pending);
    assert_eq!(
        frame.surface.readiness.completed_readbacks,
        after.completed_readbacks
    );
    assert_eq!(
        frame.surface.frame_retention,
        ViewportFrameRetention::LastCompletedOnDeviceLossOrUnavailable
    );
    assert_eq!(frame.surface.overlay_plane, ViewportOverlayPlane::Separate);
    assert_eq!(
        frame.surface.payload_route,
        ViewportPayloadRoute::CpuReadbackFrame
    );
}

#[test]
fn device_loss_freezes_the_last_completed_frame_instead_of_black() {
    let mut renderer = ViewportRenderer::new(2, 1);
    let accepted_frame = vec![12, 34, 56, 255, 78, 90, 123, 255];
    let blackout = crate::viewport::opaque_black(2, 1);
    assert_ne!(
        accepted_frame, blackout,
        "negative control must distinguish the accepted frame from the old blackout fallback"
    );
    renderer.last_frame_mut().clone_from(&accepted_frame);
    let state_before_control = renderer.gpu_state();

    assert!(!renderer.apply_device_loss(false));
    assert_eq!(renderer.gpu_state(), state_before_control);
    assert_eq!(renderer.last_frame(), accepted_frame.as_slice());

    assert!(renderer.apply_device_loss(true));
    let fallback = render_presented(&mut renderer)
        .expect("device loss should publish the last completed CPU frame");

    assert_eq!(fallback.pixels, accepted_frame);
    assert_ne!(fallback.pixels, blackout);
    assert_eq!(
        fallback.surface.frame_retention,
        ViewportFrameRetention::LastCompletedOnDeviceLossOrUnavailable
    );
    assert!(!fallback.surface.readiness.readback_pending);
    assert_eq!(
        fallback.surface.payload_route,
        ViewportPayloadRoute::CpuReadbackFrame
    );
    assert!(!renderer.has_pending_readback());
    assert!(!renderer.gpu_ready());
}

#[test]
fn resize_releases_the_store_owner_but_keeps_external_rhi_clones_alive() {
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

    let resized = render_presented(&mut renderer)
        .expect("the resized viewport should render a presentation image");
    assert_eq!(resized.surface.width, 80);
    assert_eq!(resized.surface.height, 30);
}

#[test]
fn authoring_guides_are_emitted_as_a_transparent_overlay() {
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
