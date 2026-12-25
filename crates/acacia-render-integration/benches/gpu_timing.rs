//! The device the render pass benchmarks draw with, and how they time a pass.

use std::time::Duration;

use acacia_app::App;
use acacia_benchmark_support::record_measurement;
use acacia_gpu::{GpuDevice, GpuError};
use acacia_render::GpuProfiler;
use criterion::Bencher;

use crate::render_pass_scenes as scenes;

const GPU_UNAVAILABLE: &str = "ACACIA_BENCH_UNAVAILABLE:gpu";

pub(crate) fn gpu_or_exit() -> GpuDevice {
    match GpuDevice::new(None) {
        Ok(gpu) => gpu,
        Err(GpuError::NoAdapter(_)) => {
            eprintln!("{GPU_UNAVAILABLE}");
            std::process::exit(1);
        }
        Err(error) => panic!("initialize benchmark GPU: {error}"),
    }
}

/// Report the GPU time of the passes `selects` names as the time of each frame.
pub(crate) fn time_passes(bencher: &mut Bencher<'_>, app: &mut App, gpu: &GpuDevice, selects: impl Fn(&str) -> bool) {
    bencher.iter_custom(|frames| {
        let mut micros = 0.0;
        for _ in 0..frames {
            let passes = scenes::frame_passes(app, gpu);
            let frame = scenes::pass_time(&passes, &selects);
            assert!(frame > 0.0, "the timed passes must run in every frame");
            record_measurement("gpu-nanoseconds", frame * 1_000.0);
            micros += frame;
        }
        assert_eq!(app.world.resource::<GpuProfiler>().dropped_frames(), 0);
        Duration::from_secs_f64(micros / 1e6)
    });
}

/// Name the adapter the times come from.
pub(crate) fn record_adapter(gpu: &GpuDevice) {
    acacia_benchmark_support::record_context(
        "gpu-adapter",
        &acacia_gpu::test_helpers::GpuFacts::from_device(gpu).evidence_line(),
    );
}
