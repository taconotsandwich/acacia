//! What drawing CPU-simulated particles costs the CPU: the instructions of
//! one render-only frame of each particle scene, so the simulation is not
//! counted.

use std::time::Duration;

use acacia_app::FrameExecution;
use acacia_benchmark_support::{Instructions, criterion_case};
use acacia_gpu::GpuDevice;
use criterion::measurement::Measurement;
use criterion::{Bencher, Criterion};

#[allow(dead_code, reason = "the instruction counts draw only the particle scenes")]
#[path = "../../acacia-render-integration/benches/render_pass_scenes.rs"]
mod render_pass_scenes;

use render_pass_scenes::{self as scenes, ParticleScale};

/// Count each frame of the scene `scale` and `trail` name, from preparing
/// its outputs to submitting them; waiting for the GPU is not counted.
fn count_frames(bencher: &mut Bencher<'_, Instructions>, gpu: &GpuDevice, scale: ParticleScale, trail: bool) {
    let mut app = scenes::particle_scene(gpu, scale, trail);
    bencher.iter_custom(|frames| {
        for _ in 0..frames {
            Instructions.start();
            app.run_frame(FrameExecution::RenderOnly);
            Instructions.end(());
            gpu.poll_wait().expect("the particle frame completes");
        }
        Duration::ZERO
    });
}

fn benchmark_suite(c: &mut Criterion<Instructions>) {
    let gpu = GpuDevice::new(None).expect("initialize benchmark GPU");
    let info = gpu.adapter_info();
    let adapter = format!(
        "{:?}|{}|{:?}|{:?}|{:?}|{:?}|{:?}",
        info.backend,
        info.name,
        info.vendor_id,
        info.device_id,
        info.driver,
        info.physical_device_id,
        info.device_class
    );
    acacia_benchmark_support::record_context("gpu-adapter", &adapter);
    let mut group = c.benchmark_group("particles-draw-prep");
    criterion_case!(group, "particles.draw-prep.billboard.indie", |b| {
        count_frames(b, &gpu, scenes::PARTICLES_INDIE, false);
    });
    criterion_case!(group, "particles.draw-prep.billboard.aa", |b| {
        count_frames(b, &gpu, scenes::PARTICLES_AA, false);
    });
    criterion_case!(group, "particles.draw-prep.billboard.aaa", |b| {
        count_frames(b, &gpu, scenes::PARTICLES_AAA, false);
    });
    criterion_case!(group, "particles.draw-prep.trail.indie", |b| {
        count_frames(b, &gpu, scenes::PARTICLES_INDIE, true);
    });
    criterion_case!(group, "particles.draw-prep.trail.aa", |b| {
        count_frames(b, &gpu, scenes::PARTICLES_AA, true);
    });
    criterion_case!(group, "particles.draw-prep.trail.aaa", |b| {
        count_frames(b, &gpu, scenes::PARTICLES_AAA, true);
    });
    group.finish();
    gpu.poll_and_destroy().expect("destroy benchmark GPU after completion");
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if let [action, _, destination] = args.as_slice()
        && action == "prepare"
    {
        scenes::prepare(std::path::Path::new(destination));
        return;
    }
    benches();
}
