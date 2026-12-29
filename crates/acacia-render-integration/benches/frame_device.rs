//! The device the render benchmarks draw with, frame readback, GPU pass
//! timing, and the runner's `prepare` step.

use std::time::Duration;

use acacia_app::App;
use acacia_benchmark_support::record_measurement;
use acacia_gpu::{GpuDevice, GpuError, TextureStore};
use acacia_render::{FrameTarget, GpuProfiler};
use criterion::Bencher;

/// The adapter the tests are allowed to take, waiting for each pipeline: a
/// pass whose pipeline is still being built draws nothing.
pub(crate) fn gpu_or_exit() -> GpuDevice {
    match GpuDevice::new_with_config(&acacia_gpu_test_support::gpu_test_graphics_config()) {
        Ok(gpu) => gpu.with_pipeline_waiting(true),
        Err(GpuError::NoAdapter(_)) => {
            eprintln!("ACACIA_BENCH_UNAVAILABLE:gpu");
            std::process::exit(1);
        }
        Err(error) => panic!("initialize benchmark GPU: {error}"),
    }
}

pub(crate) fn record_adapter(gpu: &GpuDevice) {
    acacia_benchmark_support::record_context(
        "gpu-adapter",
        &acacia_gpu::test_helpers::GpuFacts::from_device(gpu).evidence_line(),
    );
}

/// The pixels of the frame the app drew last, which must have rendered.
#[allow(dead_code, reason = "each render benchmark uses its subset of the device helpers")]
pub(crate) fn read_frame(app: &App, gpu: &GpuDevice) -> Vec<u8> {
    let target = app.world.resource::<FrameTarget>();
    target.render_result().expect("the frame renders");
    let textures = app.world.resource::<TextureStore>();
    let texture = textures.texture(target.texture).expect("the frame has a target");
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        texture,
        target.width,
        target.height,
    ))
}

/// Report the GPU time of the passes `selects` names from each frame `draw`
/// produces.
#[allow(dead_code, reason = "each render benchmark uses its subset of the device helpers")]
pub(crate) fn time_passes_with(
    bencher: &mut Bencher<'_>,
    app: &mut App,
    gpu: &GpuDevice,
    mut draw: impl FnMut(&mut App, &GpuDevice) -> Vec<(String, f64)>,
    selects: impl Fn(&str) -> bool,
) {
    bencher.iter_custom(|frames| {
        let mut micros = 0.0;
        for _ in 0..frames {
            let passes = draw(app, gpu);
            let frame = crate::render_pass_scenes::pass_time(&passes, &selects);
            assert!(frame > 0.0, "the timed passes must run in every frame");
            record_measurement("gpu-nanoseconds", frame * 1_000.0);
            micros += frame;
        }
        assert_eq!(app.world.resource::<GpuProfiler>().dropped_frames(), 0);
        Duration::from_secs_f64(micros / 1e6)
    });
}

/// Report the GPU time of the passes `selects` names as the time of each frame.
#[allow(dead_code, reason = "each render benchmark uses its subset of the device helpers")]
pub(crate) fn time_passes(bencher: &mut Bencher<'_>, app: &mut App, gpu: &GpuDevice, selects: impl Fn(&str) -> bool) {
    time_passes_with(bencher, app, gpu, crate::render_pass_scenes::frame_passes, selects);
}

/// Answer the runner's `prepare` step, or run `benches`.
pub(crate) fn run(benches: impl FnOnce()) {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if let [action, _, destination] = args.as_slice()
        && action == "prepare"
    {
        crate::render_pass_scenes::prepare(std::path::Path::new(destination));
        return;
    }
    benches();
}
