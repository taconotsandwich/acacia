//! Camera3D viewports that leave part of the target to other cameras.

use acacia_ecs::WorldTransform3D;
use acacia_render::{CameraClearMode, CameraViewport};
use acacia_render3d::Camera3D;

use super::{Pixel, bare_mixed_app, pixel, render};

#[test]
fn a_camera3d_clears_its_viewport_after_a_camera_that_drew_the_rest() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera3d) = bare_mixed_app(&gpu, false);
    // The right half, clearing red, after a camera clearing the window green.
    {
        let mut camera = app.world.get_component_mut::<Camera3D>(camera3d).unwrap();
        camera.set_priority(1);
        camera
            .set_viewport(CameraViewport {
                x: 0.5,
                y: 0.0,
                width: 0.5,
                height: 1.0,
            })
            .expect("valid viewport");
    }
    let first = app.world.spawn();
    app.world.add_component(
        first,
        Camera3D::default()
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(acacia_core::Color::new(0.0, 1.0, 0.0, 1.0)),
    );
    app.world.add_component(first, WorldTransform3D::default());

    let pixels = render(&mut app, &target, &gpu);

    let (left, right) = (pixel(&pixels, 16), pixel(&pixels, 48));
    assert!(
        Pixel::Greenish.matches(left) && Pixel::Reddish.matches(right),
        "got {left:?} on the left, want green; got {right:?} on the right, want red"
    );
}
