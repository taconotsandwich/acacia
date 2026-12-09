//! What the GPU spends on each render pass, read from its timestamps.

use std::hint::black_box;
use std::time::Duration;

use acacia_app::App;
use acacia_benchmark_support::{BenchmarkSamples, criterion_case, record_measurement};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_render::GpuProfiler;
use criterion::{Bencher, Criterion, SamplingMode, criterion_group};

mod render_pass_scenes;

use render_pass_scenes as scenes;

const GPU_UNAVAILABLE: &str = "ACACIA_BENCH_UNAVAILABLE:gpu";

fn gpu_or_exit() -> GpuDevice {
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
fn time_passes(bencher: &mut Bencher<'_>, app: &mut App, gpu: &GpuDevice, selects: impl Fn(&str) -> bool) {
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

fn is_cascade_map(name: &str) -> bool {
    name.starts_with("shadow_")
}

fn is_deferred_lighting(name: &str) -> bool {
    name.contains("deferred_lighting")
}

fn is_forward_lighting(name: &str) -> bool {
    name == "forward_opaque_pbr"
}

/// The 2D camera's painter pass, which draws the tilemaps.
fn is_painter(name: &str) -> bool {
    name == "sprites"
}

/// The pass that draws every particle emitter.
fn is_particle_pass(name: &str) -> bool {
    name == "vfx_billboard"
}

fn benchmark_suite(c: &mut Criterion) {
    let samples = BenchmarkSamples::require(&["sample-3d-minimal"])
        .expect("sample-3d-minimal sample must be valid before render pass benchmarks run");
    black_box(samples.workload_seed("sample-3d-minimal").unwrap());
    let gpu = gpu_or_exit();
    acacia_benchmark_support::record_context("gpu-adapter", &format!("{:?}", gpu.adapter_info()));

    let mut group = c.benchmark_group("render-pass");
    // Criterion plans its frames from the time it is told, and a pass takes
    // far less of that than a frame takes of the wall clock: a default target
    // of seconds of pass time would render for many minutes.
    group.sampling_mode(SamplingMode::Flat);
    group.sample_size(10);
    group.warm_up_time(Duration::from_millis(50));
    group.measurement_time(Duration::from_millis(50));

    {
        let (mut app, light) = scenes::shadow_scene(&gpu, false);
        scenes::start_timing(&mut app, &gpu);
        criterion_case!(group, "render-pass.directional-pcss.cascade-maps", |b| {
            time_passes(b, &mut app, &gpu, is_cascade_map);
        });
        criterion_case!(group, "render-pass.directional-pcss.lighting", |b| {
            time_passes(b, &mut app, &gpu, is_deferred_lighting);
        });
        scenes::set_cascades(&mut app, light, false);
        criterion_case!(group, "render-pass.directional-pcss.lighting-unshadowed", |b| {
            time_passes(b, &mut app, &gpu, is_deferred_lighting);
        });
    }
    {
        let (mut app, _) = scenes::shadow_scene(&gpu, true);
        scenes::start_timing(&mut app, &gpu);
        criterion_case!(group, "render-pass.contact-shadows.compute", |b| {
            time_passes(b, &mut app, &gpu, |name| name == "contact_shadows");
        });
    }
    {
        let (mut app, lights) = scenes::rect_light_scene(&gpu, false);
        scenes::start_timing(&mut app, &gpu);
        criterion_case!(group, "render-pass.rect-lights.deferred", |b| {
            time_passes(b, &mut app, &gpu, |name| name == "deferred_lighting");
        });
        scenes::set_rect_lights(&mut app, lights, false);
        criterion_case!(group, "render-pass.rect-lights.deferred-baseline", |b| {
            time_passes(b, &mut app, &gpu, |name| name == "deferred_lighting");
        });
    }
    {
        let (mut app, lights) = scenes::rect_light_scene(&gpu, true);
        scenes::start_timing(&mut app, &gpu);
        criterion_case!(group, "render-pass.rect-lights.forward", |b| {
            time_passes(b, &mut app, &gpu, is_forward_lighting);
        });
        scenes::set_rect_lights(&mut app, lights, false);
        criterion_case!(group, "render-pass.rect-lights.forward-baseline", |b| {
            time_passes(b, &mut app, &gpu, is_forward_lighting);
        });
    }
    {
        let mut app = scenes::subsurface_scene(&gpu);
        scenes::start_timing(&mut app, &gpu);
        criterion_case!(group, "render-pass.subsurface.gather", |b| {
            time_passes(b, &mut app, &gpu, |name| name == "subsurface");
        });
        criterion_case!(group, "render-pass.subsurface.lighting", |b| {
            time_passes(b, &mut app, &gpu, is_deferred_lighting);
        });
        scenes::set_subsurface(&mut app, false);
        criterion_case!(group, "render-pass.subsurface.lighting-baseline", |b| {
            time_passes(b, &mut app, &gpu, is_deferred_lighting);
        });
    }
    // Maps of an indie, an AA and an AAA 2D game: cells a side and layers.
    let tilemap = |side, layers, iso| {
        let mut app = scenes::tilemap_scene(&gpu, side, layers, iso);
        scenes::start_timing(&mut app, &gpu);
        app
    };
    {
        let mut app = tilemap(256, 1, false);
        criterion_case!(group, "render-pass.tilemap.orthogonal.indie", |b| {
            time_passes(b, &mut app, &gpu, is_painter);
        });
    }
    {
        let mut app = tilemap(1024, 4, false);
        criterion_case!(group, "render-pass.tilemap.orthogonal.aa", |b| {
            time_passes(b, &mut app, &gpu, is_painter);
        });
    }
    {
        let mut app = tilemap(4096, 8, false);
        criterion_case!(group, "render-pass.tilemap.orthogonal.aaa", |b| {
            time_passes(b, &mut app, &gpu, is_painter);
        });
    }
    {
        let mut app = tilemap(256, 1, true);
        criterion_case!(group, "render-pass.tilemap.isometric.indie", |b| {
            time_passes(b, &mut app, &gpu, is_painter);
        });
    }
    {
        let mut app = tilemap(1024, 4, true);
        criterion_case!(group, "render-pass.tilemap.isometric.aa", |b| {
            time_passes(b, &mut app, &gpu, is_painter);
        });
    }
    {
        let mut app = tilemap(4096, 8, true);
        criterion_case!(group, "render-pass.tilemap.isometric.aaa", |b| {
            time_passes(b, &mut app, &gpu, is_painter);
        });
    }
    let particles = |scale, trail| {
        let mut app = scenes::particle_scene(&gpu, scale, trail);
        scenes::start_timing(&mut app, &gpu);
        app
    };
    {
        let mut app = particles(scenes::PARTICLES_INDIE, false);
        criterion_case!(group, "render-pass.particles.billboard.indie", |b| {
            time_passes(b, &mut app, &gpu, is_particle_pass);
        });
    }
    {
        let mut app = particles(scenes::PARTICLES_AA, false);
        criterion_case!(group, "render-pass.particles.billboard.aa", |b| {
            time_passes(b, &mut app, &gpu, is_particle_pass);
        });
    }
    {
        let mut app = particles(scenes::PARTICLES_AAA, false);
        criterion_case!(group, "render-pass.particles.billboard.aaa", |b| {
            time_passes(b, &mut app, &gpu, is_particle_pass);
        });
    }
    {
        let mut app = particles(scenes::PARTICLES_INDIE, true);
        criterion_case!(group, "render-pass.particles.trail.indie", |b| {
            time_passes(b, &mut app, &gpu, is_particle_pass);
        });
    }
    {
        let mut app = particles(scenes::PARTICLES_AA, true);
        criterion_case!(group, "render-pass.particles.trail.aa", |b| {
            time_passes(b, &mut app, &gpu, is_particle_pass);
        });
    }
    {
        let mut app = particles(scenes::PARTICLES_AAA, true);
        criterion_case!(group, "render-pass.particles.trail.aaa", |b| {
            time_passes(b, &mut app, &gpu, is_particle_pass);
        });
    }
    group.finish();

    gpu.poll_and_destroy().expect("destroy benchmark GPU after completion");
}

criterion_group!(benches, benchmark_suite);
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
