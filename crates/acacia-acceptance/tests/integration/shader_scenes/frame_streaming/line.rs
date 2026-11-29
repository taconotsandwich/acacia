use acacia_app::FrameExecution;
use acacia_gpu::GpuDevice;
use acacia_gpu::test_helpers::try_init_gpu;
use acacia_line::LineRendererData;
use glam::Vec3;

use super::{counting_device, frame_writes};
use crate::shader_scenes::mixed_camera_jobs::{Pixel, bare_mixed_app_with, pixel, render};

const FRAMES: usize = 8;
/// Frames before this one may still make the copies they write into: a
/// backend that does not report when the GPU is done with a buffer makes
/// every copy before it reuses one.
const STILL_FROM: usize = 4;

/// A green line two world units wide, upright at `x` and z = 10, where the
/// camera of a mixed app, at the origin looking along +z, sees it across its
/// middle row.
fn upright_line(x: f32) -> LineRendererData {
    LineRendererData {
        points: vec![Vec3::new(x, -20.0, 10.0), Vec3::new(x, 20.0, 10.0)],
        start_width: 2.0,
        end_width: 2.0,
        start_color: [0.0, 1.0, 0.0, 1.0],
        end_color: [0.0, 1.0, 0.0, 1.0],
        ..Default::default()
    }
}

/// The writes of the still frames of a mixed app whose camera sees one line
/// that does not change, or no line.
fn still_frame_writes(gpu: &GpuDevice, line: bool) -> Vec<(u64, u64)> {
    let (mut app, _, _) = bare_mixed_app_with(gpu, false, &[]);
    if line {
        let entity = app.world.spawn();
        app.world.add_component(entity, upright_line(0.0));
    }
    let written = frame_writes(gpu, FRAMES, || {
        app.run_frame(FrameExecution::UpdateAndRender);
    });
    written[STILL_FROM..]
        .iter()
        .map(|writes| writes.total())
        .collect()
}

#[test]
fn still_frames_write_no_line_view_or_ribbons() {
    if try_init_gpu().is_none() {
        return;
    }
    let gpu = counting_device();
    let bare = still_frame_writes(&gpu, false);
    let drawn = still_frame_writes(&gpu, true);
    // Temporal camera uniforms change even in a still scene: PreRender and
    // output preparation each upload them. Drawing the line adds no writes
    // for its unchanged view or ribbon.
    let camera_bytes = 2 * std::mem::size_of::<acacia_material::CameraUniforms>() as u64;
    assert_eq!(bare, vec![(2, camera_bytes); FRAMES - STILL_FROM]);
    assert_eq!(drawn, bare);
}

#[test]
fn a_moving_line_draws_where_each_frame_puts_it() {
    let Some(gpu) = try_init_gpu() else { return };
    let (mut app, target, _) = bare_mixed_app_with(&gpu, false, &[]);
    let entity = app.world.spawn();
    app.world.add_component(entity, upright_line(0.0));
    // The 60 degree view spans x in [-5.8, 5.8] at z = 10, so x = -3 lands
    // about 16 pixels right of the middle and x = 3 as far left.
    for frame in 0..FRAMES {
        let (x, drawn, clear) = if frame % 2 == 0 {
            (-3.0, 49, 15)
        } else {
            (3.0, 15, 49)
        };
        *app.world
            .get_component_mut::<LineRendererData>(entity)
            .unwrap() = upright_line(x);
        let pixels = render(&mut app, &target, &gpu);
        let (on, off) = (pixel(&pixels, drawn), pixel(&pixels, clear));
        assert!(
            Pixel::Greenish.matches(on) && Pixel::Reddish.matches(off),
            "frame {frame}: line at x = {x} gives {on:?} at {drawn}, {off:?} at {clear}"
        );
    }
}
