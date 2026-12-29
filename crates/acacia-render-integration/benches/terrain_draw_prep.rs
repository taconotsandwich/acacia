//! Counts what the CPU does for a frame that draws a 3D terrain: streaming
//! and uploading its tiles, and recording its passes. `terrain_frame` of
//! acacia-terrain counts the streaming alone, with no graphics device.

use std::time::Duration;

use acacia_app::{FrameExecution, PendingGpuPassTimings, Time};
use acacia_benchmark_support::{Instructions, criterion_case};
use acacia_ecs::DEFAULT_FIXED_DELTA_SECS;
use acacia_gpu::GpuDevice;
use acacia_render::{FrameTarget, GpuProfiler};
use criterion::measurement::Measurement;
use criterion::{Bencher, Criterion};
use glam::Vec2;

mod frame_device;
#[allow(dead_code, reason = "the frame helpers serve several benchmarks")]
mod frame_room;
#[allow(dead_code, reason = "the scenes serve several benchmarks, and each draws its own")]
mod render_pass_scenes;
#[allow(dead_code, reason = "the scene serves the pass and the recording benchmark")]
mod terrain_scene;

use terrain_scene::{Hills, View};

/// Frames the moving camera flies for, and how far in each: two tiles in all.
const MOVING_FRAMES: u16 = 8;
const STEP: f32 = 64.0;

/// The hills, or the same frame without them, drawn until nothing loads.
fn drawn(gpu: &GpuDevice, terrain: bool) -> Hills {
    let mut hills = Hills::new(gpu, View::NearGround, terrain);
    let (app, deliver) = hills.split();
    let picture = frame_room::warm_up(app, gpu, deliver);
    // The pass is in every frame, with and without a terrain to draw.
    assert!(
        picture.has_pass(|pass| pass == "terrain_gbuffer"),
        "the terrain pass must run"
    );
    // The counted frames are those of a game that times none of its passes.
    hills.app.world.remove_resource::<GpuProfiler>();
    hills.app.world.remove_resource::<PendingGpuPassTimings>();
    hills
}

fn counted_frame(hills: &mut Hills, gpu: &GpuDevice) {
    acacia_app::engine::TimeState::of_mut(&mut hills.app.world.resource_mut::<Time>())
        .advance_seconds_before_schedule(DEFAULT_FIXED_DELTA_SECS);
    Instructions.start();
    hills.app.run_frame(FrameExecution::UpdateAndRender);
    Instructions.end(());
    gpu.poll_wait().expect("the frame completes");
    let target = hills.app.world.resource::<FrameTarget>();
    target.render_result().expect("the counted frame renders");
}

fn count_still(b: &mut Bencher<'_, Instructions>, gpu: &GpuDevice, terrain: bool) {
    let mut hills = drawn(gpu, terrain);
    let tiles = hills.tiles();
    assert_eq!(tiles[1], 0, "no tile is on its way");
    assert_eq!(tiles[2] > 40, terrain, "{} tiles are active", tiles[2]);
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            counted_frame(&mut hills, gpu);
        }
        assert_eq!(hills.tiles(), tiles, "a still camera changes no tile");
        Duration::ZERO
    });
}

/// Count [`MOVING_FRAMES`] of a camera that flies across two tiles, with new
/// tiles uploaded ahead of it.
fn count_moving(b: &mut Bencher<'_, Instructions>, gpu: &GpuDevice) {
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            let mut hills = drawn(gpu, true);
            hills.stream_as_a_game();
            let start = hills.ground();
            let before = hills.active();
            for frame in 1..=MOVING_FRAMES {
                hills.stand_at(start + Vec2::X * (f32::from(frame) * STEP));
                counted_frame(&mut hills, gpu);
                hills.deliver();
            }
            let after = hills.active();
            let new = after.iter().filter(|tile| !before.contains(tile)).count();
            assert!(new >= 8, "{new} tiles were uploaded");
        }
        Duration::ZERO
    });
}

fn benchmark_suite(c: &mut Criterion<Instructions>) {
    let gpu = frame_device::gpu_or_exit();
    frame_device::record_adapter(&gpu);
    criterion_case!(c, "terrain-draw-prep.no-terrain", |b| count_still(b, &gpu, false));
    criterion_case!(c, "terrain-draw-prep.still.256-tiles", |b| count_still(b, &gpu, true));
    criterion_case!(c, "terrain-draw-prep.moving.256-tiles", |b| count_moving(b, &gpu));
    gpu.poll_and_destroy().expect("destroy benchmark GPU after completion");
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
fn main() {
    frame_device::run(benches);
}
