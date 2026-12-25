//! The device the frame benchmarks draw with, the pixels of a frame, and the
//! runner's `prepare` step.

use acacia_app::App;
use acacia_gpu::{GpuDevice, GpuError, TextureStore};
use acacia_render::FrameTarget;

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
