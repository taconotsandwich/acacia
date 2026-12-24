use acacia_app::{App, FrameExecution};
use acacia_core::Color;
use acacia_gizmos::{GizmoDepthMode, Gizmos3D};
use acacia_gpu::GpuDevice;
use acacia_gpu::test_helpers::try_init_gpu;
use glam::Vec3;

use super::{BufferWrites, counting_device, frame_writes};
use crate::shader_scenes::mixed_camera_jobs::bare_mixed_app_with;

const FRAMES: usize = 8;
/// Frames before this one may still make the copies they write into: a
/// backend that does not report when the GPU is done with a buffer makes
/// every copy before it reuses one.
const STILL_FROM: usize = 4;

/// Queues one line and one triangle in each layer, in front of the camera,
/// which looks along +z.
fn queue_primitives(app: &mut App) {
    let mut gizmos = app.world.resource_mut::<Gizmos3D>();
    let (a, b, c) = (
        Vec3::new(-8.0, -8.0, 10.0),
        Vec3::new(8.0, -8.0, 10.0),
        Vec3::new(0.0, 8.0, 10.0),
    );
    let yellow = Color::new(1.0, 1.0, 0.0, 1.0);
    {
        let mut depth = gizmos.with_depth_mode(GizmoDepthMode::DepthTested);
        depth.line(a, b, yellow);
        depth.triangle(a, b, c, yellow);
    }
    let mut overlay = gizmos.with_depth_mode(GizmoDepthMode::Overlay);
    overlay.line(b, c, yellow);
    overlay.triangle(a, b, c, yellow);
}

/// The writes of the still frames of a mixed app that queues the same
/// immediate primitives every frame, or none.
fn still_frame_writes(gpu: &GpuDevice, primitives: bool) -> Vec<BufferWrites> {
    let (mut app, _, _) = bare_mixed_app_with(gpu, false, &[]);
    let written = frame_writes(gpu, FRAMES, || {
        if primitives {
            queue_primitives(&mut app);
        }
        app.run_frame(FrameExecution::UpdateAndRender);
    });
    written[STILL_FROM..].to_vec()
}

#[test]
fn still_frames_write_no_immediate_primitives() {
    if try_init_gpu().is_none() {
        return;
    }
    let gpu = counting_device();
    let bare = still_frame_writes(&gpu, false);
    let drawn = still_frame_writes(&gpu, true);
    // Each still frame queues the primitives of the frame before, seen from
    // the same camera, so drawing them writes nothing.
    assert_eq!(drawn, bare);
}
