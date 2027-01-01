use acacia_app::{App, FrameExecution};
use acacia_core::Vector2;
use acacia_core::engine::ToGlam;
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_gpu::GpuDevice;
use acacia_gpu::test_helpers::try_init_gpu;
use acacia_light2d::{PointLight2D, ShadowCaster};
use acacia_render::{CameraClearMode, FrameTarget};
use acacia_render2d::Camera2D;
use glam::Vec2;

use super::{counting_device, frame_writes};
use crate::shader_scenes::mixed_camera_jobs::{mixed_app, pixel, render};

const FRAMES: usize = 8;
/// Frames before this one may still make the copies they write into: a
/// backend that does not report when the GPU is done with a buffer makes
/// every copy before it reuses one.
const STILL_FROM: usize = 4;

/// A mixed app whose Camera2D, drawn over the Camera3D, sees the white
/// sprite fill its whole view, world [-32, 32] on both axes, lit by 2D
/// lighting when `lit`.
fn sprite_app(gpu: &GpuDevice, lit: bool) -> (App, FrameTarget) {
    let (mut app, target) = mixed_app(gpu, lit);
    let camera2d = app.world.spawn();
    app.world.add_component(
        camera2d,
        Camera2D::default()
            .with_priority(1)
            .with_clear_mode(CameraClearMode::DontClear),
    );
    app.world.add_component(camera2d, WorldTransform2D::default());
    (app, target)
}

/// A bright point light at `x` on the middle row, reaching most of the view.
fn spawn_light(app: &mut App, x: f32) -> acacia_ecs::Entity {
    let light = app.world.spawn();
    app.world.add_component(
        light,
        PointLight2D::default()
            .with_intensity(50.0)
            .and_then(|light| light.with_radius(24.0))
            .unwrap(),
    );
    app.world.add_component(
        light,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(x, 0.0))
            .to_world(),
    );
    light
}

/// A thin wall across the middle row at x = 0, shadowing the side of the
/// view the light is not on.
fn spawn_wall(app: &mut App) {
    let wall = app.world.spawn();
    app.world.add_component(
        wall,
        ShadowCaster::default()
            .with_shape(vec![
                Vector2::new(-1.0, -8.0),
                Vector2::new(1.0, -8.0),
                Vector2::new(1.0, 8.0),
                Vector2::new(-1.0, 8.0),
            ])
            .unwrap(),
    );
    app.world.add_component(wall, WorldTransform2D::default());
}

/// The writes of the still frames of a [`sprite_app`], with a light and a
/// wall the light casts a shadow from when `lights`.
fn still_frame_writes(gpu: &GpuDevice, lit: bool, lights: bool) -> Vec<(u64, u64)> {
    let (mut app, _) = sprite_app(gpu, lit);
    if lights {
        spawn_light(&mut app, -8.0);
        spawn_wall(&mut app);
    }
    let written = frame_writes(gpu, FRAMES, || {
        app.run_frame(FrameExecution::UpdateAndRender);
    });
    written[STILL_FROM..].iter().map(|writes| writes.total()).collect()
}

#[test]
fn still_frames_write_no_2d_lights_view_or_shadows() {
    if try_init_gpu().is_none() {
        return;
    }
    let gpu = counting_device();
    let unlit = still_frame_writes(&gpu, false, false);
    let dark = still_frame_writes(&gpu, true, false);
    let lit = still_frame_writes(&gpu, true, true);
    // 2D lighting adds no writes to a still frame: with no lights, the light
    // pass finds the empty light list and its view in place, and with a
    // light and a wall, the lights and the shadow data too. Compare total
    // counts and bytes because the allocator may use a direct or staged write.
    assert_eq!(dark, unlit);
    assert_eq!(lit, unlit);
}

/// Bright on all three channels.
fn bright(got: [u8; 4]) -> bool {
    got[..3].iter().all(|&channel| channel >= 160)
}

/// Black, as a sprite no light reaches is.
fn dark(got: [u8; 4]) -> bool {
    got[..3].iter().all(|&channel| channel <= 16)
}

#[test]
fn a_moving_light_lights_and_shadows_where_each_frame_puts_it() {
    let Some(gpu) = try_init_gpu() else { return };
    let (mut app, target) = sprite_app(&gpu, true);
    let light = spawn_light(&mut app, -8.0);
    spawn_wall(&mut app);
    // Pixel 24 sees world x = -7.5 and pixel 40 world x = 8.5: the side the
    // light is on is lit, and the wall shadows the other.
    for frame in 0..FRAMES {
        let (x, lit, shadowed) = if frame % 2 == 0 { (-8.0, 24, 40) } else { (8.0, 40, 24) };
        let mut wt = app.world.get_component_mut::<WorldTransform2D>(light).unwrap();
        *wt = acacia_ecs::engine::world_transform_2d(Vec2::new(x, 0.0), wt.rotation(), wt.scale().to_glam());
        let pixels = render(&mut app, &target, &gpu);
        let (on, off) = (pixel(&pixels, lit), pixel(&pixels, shadowed));
        assert!(
            bright(on) && dark(off),
            "frame {frame}: light at x = {x} gives {on:?} at {lit}, {off:?} at {shadowed}"
        );
    }
}
