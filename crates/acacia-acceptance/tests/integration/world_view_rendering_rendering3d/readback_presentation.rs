use acacia_ecs::GlobalTransform3D;
use acacia_light3d::PointLight3D;
use acacia_rendering_editor::viewport::ViewportRenderer;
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
