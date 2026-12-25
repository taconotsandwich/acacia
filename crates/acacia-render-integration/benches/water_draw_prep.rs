//! Counts what the CPU does for a frame that draws an ocean: moving its waves
//! for the game's queries, reducing the phases of the cascades the GPU
//! raises, and recording its passes, against the same frame without water.

use std::time::Duration;

use acacia_app::{FrameExecution, PendingGpuPassTimings, Time};
use acacia_benchmark_support::{Instructions, criterion_case};
use acacia_ecs::DEFAULT_FIXED_DELTA_SECS;
use acacia_gpu::GpuDevice;
use acacia_render::{FrameTarget, GpuProfiler};
use criterion::measurement::Measurement;
use criterion::{Bencher, Criterion};

mod frame_device;
#[allow(dead_code, reason = "the frame helpers serve several benchmarks")]
mod frame_room;
#[allow(dead_code, reason = "the scenes serve several benchmarks, and each draws its own")]
mod render_pass_scenes;
mod water_scene;

/// Count a frame of the sea, with its passes in the frame when it holds water.
fn count_frame(b: &mut Bencher<'_, Instructions>, gpu: &GpuDevice, water: bool) {
    let mut app = water_scene::sea(gpu, water);
    let picture = frame_room::warm_up(&mut app, gpu, |_| {});
    assert_eq!(picture.has_pass(|pass| pass == "water"), water, "the water's pass");
    // The counted frames are those of a game that times none of its passes.
    app.world.remove_resource::<GpuProfiler>();
    app.world.remove_resource::<PendingGpuPassTimings>();
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
                .advance_seconds_before_schedule(DEFAULT_FIXED_DELTA_SECS);
            Instructions.start();
            app.run_frame(FrameExecution::UpdateAndRender);
            Instructions.end(());
            gpu.poll_wait().expect("the frame completes");
            let target = app.world.resource::<FrameTarget>();
            target.render_result().expect("the counted frame renders");
        }
        Duration::ZERO
    });
}

fn benchmark_suite(c: &mut Criterion<Instructions>) {
    let gpu = frame_device::gpu_or_exit();
    frame_device::record_adapter(&gpu);
    criterion_case!(c, "water-draw-prep.no-water", |b| count_frame(b, &gpu, false));
    criterion_case!(c, "water-draw-prep.1-ocean", |b| count_frame(b, &gpu, true));
    gpu.poll_and_destroy().expect("destroy benchmark GPU after completion");
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
fn main() {
    frame_device::run(benches);
}
