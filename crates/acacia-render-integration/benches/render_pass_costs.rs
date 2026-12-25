//! What the GPU spends on each render pass, read from its timestamps, and
//! what the CPU spends on each frame of the mesh deformation scenes.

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

/// Report the CPU time each frame takes to update and record.
#[cfg(any(feature = "acacia-animation3d", feature = "acacia-cloth"))]
fn time_cpu_frames(bencher: &mut Bencher<'_>, app: &mut App, gpu: &GpuDevice) {
    bencher.iter_custom(|frames| {
        let mut total = Duration::ZERO;
        for _ in 0..frames {
            let (cpu, _) = scenes::timed_frame(app, gpu);
            record_measurement("nanoseconds", cpu.as_nanos() as f64);
            total += cpu;
        }
        total
    });
}

/// The scene `build` makes, built on the first case that runs it: a process
/// the runner filters to another case never pays for it.
#[cfg(any(feature = "acacia-animation3d", feature = "acacia-cloth"))]
fn started<'a>(scene: &'a mut Option<App>, gpu: &GpuDevice, build: impl FnOnce() -> App) -> &'a mut App {
    scene.get_or_insert_with(|| {
        let mut app = build();
        scenes::start_timing(&mut app, gpu);
        app
    })
}

#[cfg(feature = "acacia-animation3d")]
fn is_deformation(name: &str) -> bool {
    name == "skinned_mesh_deform"
}

#[cfg(feature = "acacia-cloth")]
fn is_surface_frame(name: &str) -> bool {
    name == "mesh_surface_frame"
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

fn is_line_ribbons(name: &str) -> bool {
    name == "line_ribbons"
}

/// The pass that draws every particle emitter.
fn is_particle_pass(name: &str) -> bool {
    name == "vfx_billboard"
}

/// The 2D painter pass and any GPU sprite preparation passes.
fn is_sprites(name: &str) -> bool {
    name == "sprites" || name.starts_with("sprite_")
}

fn benchmark_suite(c: &mut Criterion) {
    let samples = BenchmarkSamples::require(&["sample-3d-minimal"])
        .expect("sample-3d-minimal sample must be valid before render pass benchmarks run");
    black_box(samples.workload_seed("sample-3d-minimal").unwrap());
    let gpu = gpu_or_exit();
    acacia_benchmark_support::record_context(
        "gpu-adapter",
        &acacia_gpu::test_helpers::GpuFacts::from_device(&gpu).evidence_line(),
    );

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
    // Indie, AA and AAA counts of 64-point lines.
    {
        let mut app = scenes::line_scene(&gpu, 50);
        scenes::start_timing(&mut app, &gpu);
        criterion_case!(group, "render-pass.lines.indie", |b| {
            time_passes(b, &mut app, &gpu, is_line_ribbons);
        });
    }
    {
        let mut app = scenes::line_scene(&gpu, 500);
        scenes::start_timing(&mut app, &gpu);
        criterion_case!(group, "render-pass.lines.aa", |b| {
            time_passes(b, &mut app, &gpu, is_line_ribbons);
        });
    }
    {
        let mut app = scenes::line_scene(&gpu, 5000);
        scenes::start_timing(&mut app, &gpu);
        criterion_case!(group, "render-pass.lines.aaa", |b| {
            time_passes(b, &mut app, &gpu, is_line_ribbons);
        });
    }
    // Indie and AA scene sizes.
    {
        let mut app = scenes::opaque_scene(&gpu, 2_000);
        scenes::start_timing(&mut app, &gpu);
        criterion_case!(group, "render-pass.opaque.gbuffer.2000", |b| {
            time_passes(b, &mut app, &gpu, |name| name == "gbuffer");
        });
    }
    {
        let mut app = scenes::opaque_scene(&gpu, 20_000);
        scenes::start_timing(&mut app, &gpu);
        criterion_case!(group, "render-pass.opaque.gbuffer.20000", |b| {
            time_passes(b, &mut app, &gpu, |name| name == "gbuffer");
        });
    }
    // Morphed static meshes, vertices by meshes: 4,096 by 4 for indie, 16,384
    // by 16 for AA and 65,536 by 32 for AAA.
    #[cfg(feature = "acacia-animation3d")]
    {
        let mut scene = None;
        let build = || scenes::deform::static_morph_scene(&gpu, 64, 4);
        criterion_case!(group, "render-pass.static-morph.indie.deform", |b| {
            time_passes(b, started(&mut scene, &gpu, build), &gpu, is_deformation);
        });
        criterion_case!(group, "render-pass.static-morph.indie.cpu-frame", |b| {
            time_cpu_frames(b, started(&mut scene, &gpu, build), &gpu);
        });
    }
    #[cfg(feature = "acacia-animation3d")]
    {
        let mut scene = None;
        let build = || scenes::deform::static_morph_scene(&gpu, 128, 16);
        criterion_case!(group, "render-pass.static-morph.aa.deform", |b| {
            time_passes(b, started(&mut scene, &gpu, build), &gpu, is_deformation);
        });
        criterion_case!(group, "render-pass.static-morph.aa.cpu-frame", |b| {
            time_cpu_frames(b, started(&mut scene, &gpu, build), &gpu);
        });
    }
    #[cfg(feature = "acacia-animation3d")]
    {
        let mut scene = None;
        let build = || scenes::deform::static_morph_scene(&gpu, 256, 32);
        criterion_case!(group, "render-pass.static-morph.aaa.deform", |b| {
            time_passes(b, started(&mut scene, &gpu, build), &gpu, is_deformation);
        });
        criterion_case!(group, "render-pass.static-morph.aaa.cpu-frame", |b| {
            time_cpu_frames(b, started(&mut scene, &gpu, build), &gpu);
        });
    }
    // Cloth, particles by cloths: 1,024 by 4 for indie, 4,096 by 8 for AA and
    // 16,384 by 16 for AAA.
    #[cfg(feature = "acacia-cloth")]
    {
        let mut scene = None;
        let build = || scenes::deform::cloth_scene(&gpu, 32, 4);
        criterion_case!(group, "render-pass.cloth.indie.surface-frame", |b| {
            time_passes(b, started(&mut scene, &gpu, build), &gpu, is_surface_frame);
        });
        criterion_case!(group, "render-pass.cloth.indie.cpu-frame", |b| {
            time_cpu_frames(b, started(&mut scene, &gpu, build), &gpu);
        });
    }
    #[cfg(feature = "acacia-cloth")]
    {
        let mut scene = None;
        let build = || scenes::deform::cloth_scene(&gpu, 64, 8);
        criterion_case!(group, "render-pass.cloth.aa.surface-frame", |b| {
            time_passes(b, started(&mut scene, &gpu, build), &gpu, is_surface_frame);
        });
        criterion_case!(group, "render-pass.cloth.aa.cpu-frame", |b| {
            time_cpu_frames(b, started(&mut scene, &gpu, build), &gpu);
        });
    }
    #[cfg(feature = "acacia-cloth")]
    {
        let mut scene = None;
        let build = || scenes::deform::cloth_scene(&gpu, 128, 16);
        criterion_case!(group, "render-pass.cloth.aaa.surface-frame", |b| {
            time_passes(b, started(&mut scene, &gpu, build), &gpu, is_surface_frame);
        });
        criterion_case!(group, "render-pass.cloth.aaa.cpu-frame", |b| {
            time_cpu_frames(b, started(&mut scene, &gpu, build), &gpu);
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
    // 2D sprites across indie, AA and AAA counts and atlas counts.
    let sprites = |count, atlases| {
        let mut app = scenes::sprite_scene(&gpu, count, atlases);
        scenes::start_timing(&mut app, &gpu);
        app
    };
    {
        let mut app = sprites(1_000, 4);
        criterion_case!(group, "render-pass.sprites.indie", |b| {
            time_passes(b, &mut app, &gpu, is_sprites);
        });
    }
    {
        let mut app = sprites(10_000, 16);
        criterion_case!(group, "render-pass.sprites.aa", |b| {
            time_passes(b, &mut app, &gpu, is_sprites);
        });
    }
    {
        let mut app = sprites(50_000, 64);
        criterion_case!(group, "render-pass.sprites.aaa", |b| {
            time_passes(b, &mut app, &gpu, is_sprites);
        });
    }
    // Indie, AA and AAA transparent and billboard scene sizes.
    {
        let mut app = scenes::transparent_scene(&gpu, 256);
        scenes::start_timing(&mut app, &gpu);
        criterion_case!(group, "render-pass.transparent.256", |b| {
            time_passes(b, &mut app, &gpu, |name| name == "transparent");
        });
    }
    {
        let mut app = scenes::transparent_scene(&gpu, 2_000);
        scenes::start_timing(&mut app, &gpu);
        criterion_case!(group, "render-pass.transparent.2000", |b| {
            time_passes(b, &mut app, &gpu, |name| name == "transparent");
        });
    }
    {
        let mut app = scenes::transparent_scene(&gpu, 20_000);
        scenes::start_timing(&mut app, &gpu);
        criterion_case!(group, "render-pass.transparent.20000", |b| {
            time_passes(b, &mut app, &gpu, |name| name == "transparent");
        });
    }
    {
        let mut app = scenes::billboard_scene(&gpu, 256);
        scenes::start_timing(&mut app, &gpu);
        criterion_case!(group, "render-pass.billboards.256", |b| {
            time_passes(b, &mut app, &gpu, |name| name == "transparent");
        });
    }
    {
        let mut app = scenes::billboard_scene(&gpu, 2_000);
        scenes::start_timing(&mut app, &gpu);
        criterion_case!(group, "render-pass.billboards.2000", |b| {
            time_passes(b, &mut app, &gpu, |name| name == "transparent");
        });
    }
    {
        let mut app = scenes::billboard_scene(&gpu, 20_000);
        scenes::start_timing(&mut app, &gpu);
        criterion_case!(group, "render-pass.billboards.20000", |b| {
            time_passes(b, &mut app, &gpu, |name| name == "transparent");
        });
    }
    // One object in 100, one in 10 and every object drawing its own base color.
    let overridden = |mut app: App, every| {
        scenes::overrides::override_base_color(&mut app, every);
        scenes::start_timing(&mut app, &gpu);
        app
    };
    {
        let mut app = overridden(scenes::opaque_scene(&gpu, 2_000), 100);
        criterion_case!(group, "render-pass.opaque.gbuffer.2000.overridden-1", |b| {
            time_passes(b, &mut app, &gpu, |name| name == "gbuffer");
        });
    }
    {
        let mut app = overridden(scenes::opaque_scene(&gpu, 2_000), 10);
        criterion_case!(group, "render-pass.opaque.gbuffer.2000.overridden-10", |b| {
            time_passes(b, &mut app, &gpu, |name| name == "gbuffer");
        });
    }
    {
        let mut app = overridden(scenes::opaque_scene(&gpu, 2_000), 1);
        criterion_case!(group, "render-pass.opaque.gbuffer.2000.overridden-100", |b| {
            time_passes(b, &mut app, &gpu, |name| name == "gbuffer");
        });
    }
    {
        let mut app = overridden(scenes::opaque_scene(&gpu, 20_000), 100);
        criterion_case!(group, "render-pass.opaque.gbuffer.20000.overridden-1", |b| {
            time_passes(b, &mut app, &gpu, |name| name == "gbuffer");
        });
    }
    {
        let mut app = overridden(scenes::opaque_scene(&gpu, 20_000), 10);
        criterion_case!(group, "render-pass.opaque.gbuffer.20000.overridden-10", |b| {
            time_passes(b, &mut app, &gpu, |name| name == "gbuffer");
        });
    }
    {
        let mut app = overridden(scenes::opaque_scene(&gpu, 20_000), 1);
        criterion_case!(group, "render-pass.opaque.gbuffer.20000.overridden-100", |b| {
            time_passes(b, &mut app, &gpu, |name| name == "gbuffer");
        });
    }
    {
        let mut app = overridden(scenes::transparent_scene(&gpu, 2_000), 10);
        criterion_case!(group, "render-pass.transparent.2000.overridden-10", |b| {
            time_passes(b, &mut app, &gpu, |name| name == "transparent");
        });
    }
    {
        let mut app = overridden(scenes::billboard_scene(&gpu, 2_000), 10);
        criterion_case!(group, "render-pass.billboards.2000.overridden-10", |b| {
            time_passes(b, &mut app, &gpu, |name| name == "transparent");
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
