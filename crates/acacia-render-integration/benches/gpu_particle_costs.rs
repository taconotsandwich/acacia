//! What particles cost that the GPU simulates itself: the simulation and sort
//! dispatches, the CPU's work to record those, the pass that draws the
//! particles at 1920x1080, and a whole frame against the same scene without
//! its effects. Simulation cases keep at most 24 emitters so submissions stay
//! below the amdgpu driver's 33-submission queue blocking threshold; the draw
//! and frame cases run at the scales `render_pass_costs` draws CPU emitters at.

use std::time::{Duration, Instant};

use acacia_app::{App, FrameExecution, Time};
use acacia_benchmark_support::{criterion_case, record_measurement};
use acacia_core::{AssetId, AssetRef, AssetState};
use acacia_ecs::world::World;
use acacia_ecs::{Active, Entity};
use acacia_gpu::{GpuDevice, GpuError, TextureStore};
use acacia_loader::AssetServer;
use acacia_particles2d::{GpuParticleSystem2D, ParticlePlugin2D, ParticleRenderPlugin2D};
use acacia_particles3d::{CpuParticleSystem3D, GpuParticleSystem3D};
use acacia_render::{FrameTarget, GpuProfiler};
use acacia_vfx::engine::{effect, run_gpu_particles, set_gpu_particle_readback};
use acacia_vfx::{EmitterShapeDesc, ParticleEffect, ParticleValue};
use criterion::{Bencher, Criterion, SamplingMode, criterion_group};
use glam::{Vec2, Vec3};

#[allow(dead_code, reason = "these cases need a few of the shared scenes")]
mod render_pass_scenes;

use render_pass_scenes as scenes;
use render_pass_scenes::{HEIGHT, ParticleScale, WIDTH};

const GPU_UNAVAILABLE: &str = "ACACIA_BENCH_UNAVAILABLE:gpu";
/// The step of a timed frame.
const DT: f32 = 1.0 / 60.0;
/// The step that fills the emitters, and how many of them outlast the two
/// seconds a particle lives.
const FILL_DT: f32 = 1.0 / 30.0;
const FILL_STEPS: usize = 75;

/// The particles of [`scenes::PARTICLES_AA`] and [`scenes::PARTICLES_AAA`] in
/// at most 24 emitters so per-emitter uploads never hit a driver's 33rd
/// pending submission block.
const SIMULATED_32K: ParticleScale = ParticleScale {
    emitters: 16,
    particles: 2048,
};
const SIMULATED_98K: ParticleScale = ParticleScale {
    emitters: 24,
    particles: 4096,
};

fn gpu_or_exit() -> GpuDevice {
    match GpuDevice::new_with_config(&acacia_gpu_test_support::gpu_test_graphics_config()) {
        Ok(gpu) => gpu,
        Err(GpuError::NoAdapter(_)) => {
            eprintln!("{GPU_UNAVAILABLE}");
            std::process::exit(1);
        }
        Err(error) => panic!("initialize benchmark GPU: {error}"),
    }
}

/// Where an emitter's live particles are on the device, `None` while it has
/// no buffers there.
type ReadPositions = fn(&World, Entity) -> Option<Vec<Vec3>>;

fn positions_3d(world: &World, emitter: Entity) -> Option<Vec<Vec3>> {
    let particles = acacia_particles3d::engine::read_gpu_particles(world, emitter)?;
    Some(particles.iter().map(|particle| particle.position).collect())
}

fn positions_2d(world: &World, emitter: Entity) -> Option<Vec<Vec3>> {
    let particles = acacia_particles2d::engine::read_gpu_particles(world, emitter)?;
    Some(particles.iter().map(|particle| particle.position.extend(0.0)).collect())
}

/// A scene whose GPU emitters are full.
struct Effects {
    app: App,
    emitters: Vec<Entity>,
    /// The particles each emitter keeps alive.
    particles: usize,
    read: ReadPositions,
    /// What the scene looks like without its emitters.
    bare: Vec<u8>,
}

impl Effects {
    /// Take `app`, which has no emitters yet, let `spawn` add them and fill
    /// them. Fails when the emitters stay empty or draw nothing.
    fn new(
        gpu: &GpuDevice,
        mut app: App,
        particles: u32,
        read: ReadPositions,
        spawn: impl FnOnce(&mut App) -> Vec<Entity>,
    ) -> Self {
        // The readback serves scripts that ask how many particles live.
        set_gpu_particle_readback(&mut app.world, false);
        scenes::start_timing(&mut app, gpu);
        // Warmed up, a pipeline is built before the first frame that needs it.
        let bare = gpu.pipeline_cache().warmup(|| {
            for _ in 0..2 {
                draw(&mut app, gpu);
            }
            pixels(&app, gpu)
        });
        let emitters = spawn(&mut app);
        gpu.pipeline_cache().warmup(|| {
            for _ in 0..FILL_STEPS {
                update(&mut app, FILL_DT);
                run_gpu_particles(&mut app.world);
                gpu.poll_wait().expect("the simulation completes");
            }
            for _ in 0..2 {
                draw(&mut app, gpu);
            }
        });
        let scene = Self {
            app,
            emitters,
            particles: particles as usize,
            read,
            bare,
        };
        scene.assert_drawn(gpu);
        scene
    }

    /// Where every live particle is. Fails unless the emitters are full.
    fn positions(&self) -> Vec<Vec<Vec3>> {
        self.emitters
            .iter()
            .map(|&emitter| {
                let positions = (self.read)(&self.app.world, emitter).expect("the emitter has its buffers");
                assert!(
                    positions.len() * 10 >= self.particles * 9,
                    "{} of {} particles are alive",
                    positions.len(),
                    self.particles
                );
                positions
            })
            .collect()
    }

    fn assert_drawn(&self, gpu: &GpuDevice) {
        let changed = changed_pixels(&self.bare, &pixels(&self.app, gpu));
        let frame = (WIDTH * HEIGHT) as usize;
        assert!(changed * 100 > frame, "the particles cover {changed} of {frame} pixels");
    }

    fn remove(&mut self, gpu: &GpuDevice) {
        for emitter in self.emitters.drain(..) {
            assert!(self.app.world.despawn(emitter));
        }
        draw(&mut self.app, gpu);
        assert_eq!(
            changed_pixels(&self.bare, &pixels(&self.app, gpu)),
            0,
            "a removed emitter still draws"
        );
    }
}

fn update(app: &mut App, dt: f32) {
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_seconds_before_schedule(dt);
    app.run_frame(FrameExecution::UpdateOnly);
}

/// Update and render one frame. Returns its passes and the microseconds each
/// took the GPU.
fn draw(app: &mut App, gpu: &GpuDevice) -> Vec<(String, f64)> {
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_seconds_before_schedule(DT);
    scenes::frame_passes(app, gpu)
}

fn pixels(app: &App, gpu: &GpuDevice) -> Vec<u8> {
    let target = app.world.resource::<FrameTarget>();
    target.render_result().expect("the frame rendered");
    let textures = app.world.resource::<TextureStore>();
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(target.texture).expect("the target has its texture"),
        WIDTH,
        HEIGHT,
    ))
}

fn changed_pixels(before: &[u8], after: &[u8]) -> usize {
    assert_eq!(before.len(), after.len());
    let (before, after) = (before.as_chunks::<4>().0, after.as_chunks::<4>().0);
    before
        .iter()
        .zip(after)
        .filter(|(before, after)| before != after)
        .count()
}

/// The emitters of `scenes::particle_scene`, with the same effect and seeds,
/// simulated on the GPU.
fn effects_3d(gpu: &GpuDevice, scale: ParticleScale) -> Effects {
    let mut app = scenes::particle_scene(gpu, scale, false);
    let mut systems = Vec::new();
    app.world
        .query_each::<(Entity, &CpuParticleSystem3D), Active, ()>(|(emitter, system)| {
            systems.push((
                emitter,
                GpuParticleSystem3D::from_ref(system.effect()).with_seed(system.seed()),
            ));
        });
    assert_eq!(systems.len(), scale.emitters as usize);
    for (emitter, _) in &systems {
        assert!(app.world.remove_component::<CpuParticleSystem3D>(*emitter));
    }
    Effects::new(gpu, app, scale.particles, positions_3d, |app| {
        systems
            .into_iter()
            .map(|(emitter, system)| {
                app.world.add_component(emitter, system);
                emitter
            })
            .collect()
    })
}

/// A looping spray of `particles` a few pixels across, at one unit a pixel.
fn effect_2d(particles: u32) -> ParticleEffect {
    const LIFETIME: f32 = 2.0;
    let mut spray = ParticleEffect::default();
    effect::lifecycle_mut(&mut spray).max_particles = particles;
    effect::lifecycle_mut(&mut spray).looping = true;
    effect::emission_mut(&mut spray).rate_over_time = ParticleValue::constant(particles as f32 / LIFETIME);
    *effect::shape_mut(&mut spray) = EmitterShapeDesc::Circle { radius: 40.0 };
    effect::initial_mut(&mut spray).lifetime = ParticleValue::constant(LIFETIME);
    effect::initial_mut(&mut spray).speed = ParticleValue::constant(40.0);
    effect::initial_mut(&mut spray).size = ParticleValue::constant(12.0);
    spray
}

/// `scale`'s emitters on a grid over the sprites of an indie 2D game.
fn effects_2d(gpu: &GpuDevice, scale: ParticleScale) -> Effects {
    let mut app = scenes::sprite_scene(gpu, 1_000, 4);
    app.add_plugin(ParticlePlugin2D);
    app.add_plugin(ParticleRenderPlugin2D);
    let id = AssetId::new();
    let value = acacia_binary::to_value(effect_2d(scale.particles)).expect("the effect serializes");
    let bytes = acacia_binary::binary_value::encode(&value).expect("the effect encodes");
    let handle = app
        .world
        .resource_mut::<AssetServer>()
        .load_from_bytes::<ParticleEffect>(id, &bytes);
    assert_eq!(handle.state(), AssetState::Loaded);
    let side = (scale.emitters as f32).sqrt().ceil() as u32;
    let spacing = Vec2::new(WIDTH as f32, HEIGHT as f32) / side as f32;
    Effects::new(gpu, app, scale.particles, positions_2d, |app| {
        (0..scale.emitters)
            .map(|index| {
                let cell = Vec2::new((index % side) as f32, (index / side) as f32) + 0.5 - side as f32 / 2.0;
                let emitter = app.world.spawn();
                let system = GpuParticleSystem2D::from_ref(AssetRef::new(id)).with_seed(u64::from(index));
                app.world.add_component(emitter, system);
                app.world.add_component(
                    emitter,
                    acacia_ecs::Transform2D::identity()
                        .with_local_position(cell * spacing)
                        .to_world(),
                );
                emitter
            })
            .collect()
    })
}

/// Report the GPU time of the dispatches that simulate and sort each frame,
/// recorded by `GpuProfiler` in the same submission as the compute passes.
fn time_simulation(bencher: &mut Bencher<'_>, scene: &mut Effects, gpu: &GpuDevice) {
    let before = scene.positions();
    bencher.iter_custom(|frames| {
        let dropped = scene.app.world.resource::<GpuProfiler>().dropped_frames();
        let mut micros = 0.0;
        for _ in 0..frames {
            update(&mut scene.app, DT);
            run_gpu_particles(&mut scene.app.world);
            gpu.poll_wait().expect("the simulation completes");
            let mut resolved =
                std::mem::take(&mut scene.app.world.resource_mut::<acacia_app::PendingGpuPassTimings>().0);
            resolved.extend(scene.app.world.resource_mut::<GpuProfiler>().resolve(gpu).unwrap());
            let passes: Vec<(String, f64)> = resolved
                .into_iter()
                .flat_map(|frame| frame.passes)
                .map(|pass| (pass.name, pass.duration_us))
                .collect();
            assert!(
                passes.iter().any(|(name, _)| name == "vfx_gpu_simulate"),
                "the GPU particle simulation pass must be timed: {passes:?}"
            );
            let frame = scenes::pass_time(&passes, |name| matches!(name, "vfx_gpu_simulate" | "vfx_gpu_sort"));
            assert!(frame > 0.0, "the simulation must take the GPU some time");
            record_measurement("gpu-nanoseconds", frame * 1_000.0);
            micros += frame;
        }
        assert_eq!(
            scene.app.world.resource::<GpuProfiler>().dropped_frames(),
            dropped,
            "a timed simulation frame lost its times"
        );
        Duration::from_secs_f64(micros / 1e6)
    });
    for (before, after) in before.iter().zip(&scene.positions()) {
        assert_ne!(before, after, "an emitter was not simulated");
    }
}

/// Report the CPU time the executor takes to record and submit each frame's
/// dispatches while the GPU is idle.
fn time_recording(bencher: &mut Bencher<'_>, scene: &mut Effects, gpu: &GpuDevice) {
    let before = scene.positions();
    let profiler = scene.app.world.remove_resource::<GpuProfiler>();
    bencher.iter_custom(|frames| {
        let mut elapsed = Duration::ZERO;
        for _ in 0..frames {
            update(&mut scene.app, DT);
            let start = Instant::now();
            run_gpu_particles(&mut scene.app.world);
            let frame = start.elapsed();
            gpu.poll_wait().expect("the simulation completes");
            record_measurement("nanoseconds", frame.as_secs_f64() * 1e9);
            elapsed += frame;
        }
        elapsed
    });
    if let Some(profiler) = profiler {
        scene.app.world.insert_resource(profiler);
    }
    for (before, after) in before.iter().zip(&scene.positions()) {
        assert_ne!(before, after, "an emitter was not simulated");
    }
}

/// Report the GPU time of the passes `selects` names as the time of each frame.
fn time_passes(bencher: &mut Bencher<'_>, app: &mut App, gpu: &GpuDevice, selects: impl Fn(&str) -> bool) {
    bencher.iter_custom(|frames| {
        let mut micros = 0.0;
        for _ in 0..frames {
            let frame = scenes::pass_time(&draw(app, gpu), &selects);
            assert!(frame > 0.0, "the timed passes must run in every frame");
            record_measurement("gpu-nanoseconds", frame * 1_000.0);
            micros += frame;
        }
        assert_eq!(app.world.resource::<GpuProfiler>().dropped_frames(), 0);
        Duration::from_secs_f64(micros / 1e6)
    });
}

/// Time the pass that draws every emitter.
fn time_draw(bencher: &mut Bencher<'_>, scene: &mut Effects, gpu: &GpuDevice) {
    time_passes(bencher, &mut scene.app, gpu, |name| name == "vfx_billboard");
    scene.assert_drawn(gpu);
}

fn benchmark_suite(c: &mut Criterion) {
    let gpu = &gpu_or_exit();
    acacia_benchmark_support::record_context(
        "gpu-adapter",
        &acacia_gpu::test_helpers::GpuFacts::from_device(gpu).evidence_line(),
    );

    let mut group = c.benchmark_group("gpu-particles");
    // Criterion plans its frames from the time it is told, and a pass takes
    // far less of that than a frame takes of the wall clock: a default target
    // of seconds of pass time would render for many minutes.
    group.sampling_mode(SamplingMode::Flat);
    group.sample_size(10);
    group.warm_up_time(Duration::from_millis(50));
    group.measurement_time(Duration::from_millis(50));

    criterion_case!(group, "gpu-particles.simulate.3d.2048", |b| {
        time_simulation(b, &mut effects_3d(gpu, scenes::PARTICLES_INDIE), gpu);
    });
    criterion_case!(group, "gpu-particles.simulate.3d.32768", |b| {
        time_simulation(b, &mut effects_3d(gpu, SIMULATED_32K), gpu);
    });
    criterion_case!(group, "gpu-particles.simulate.3d.98304", |b| {
        time_simulation(b, &mut effects_3d(gpu, SIMULATED_98K), gpu);
    });
    criterion_case!(group, "gpu-particles.simulate.2d.32768", |b| {
        time_simulation(b, &mut effects_2d(gpu, SIMULATED_32K), gpu);
    });

    // Each scene is built by the first of its cases that runs, so a process
    // the runner filters to one case builds one scene.
    {
        let mut scene = None;
        let build = || effects_3d(gpu, scenes::PARTICLES_INDIE);
        criterion_case!(group, "gpu-particles.record.3d.indie", |b| {
            time_recording(b, scene.get_or_insert_with(build), gpu);
        });
        criterion_case!(group, "gpu-particles.draw.3d.indie", |b| {
            time_draw(b, scene.get_or_insert_with(build), gpu);
        });
    }
    {
        let mut scene = None;
        let build = || effects_3d(gpu, scenes::PARTICLES_AA);
        criterion_case!(group, "gpu-particles.record.3d.aa", |b| {
            time_recording(b, scene.get_or_insert_with(build), gpu);
        });
        criterion_case!(group, "gpu-particles.draw.3d.aa", |b| {
            time_draw(b, scene.get_or_insert_with(build), gpu);
        });
        criterion_case!(group, "gpu-particles.frame.3d.aa", |b| {
            time_passes(b, &mut scene.get_or_insert_with(build).app, gpu, |_| true);
        });
        criterion_case!(group, "gpu-particles.frame.3d.aa-baseline", |b| {
            let scene = scene.get_or_insert_with(build);
            scene.remove(gpu);
            time_passes(b, &mut scene.app, gpu, |_| true);
        });
    }
    {
        let mut scene = None;
        let build = || effects_3d(gpu, scenes::PARTICLES_AAA);
        criterion_case!(group, "gpu-particles.record.3d.aaa", |b| {
            time_recording(b, scene.get_or_insert_with(build), gpu);
        });
        criterion_case!(group, "gpu-particles.draw.3d.aaa", |b| {
            time_draw(b, scene.get_or_insert_with(build), gpu);
        });
    }
    {
        let mut scene = None;
        let build = || effects_2d(gpu, scenes::PARTICLES_AA);
        criterion_case!(group, "gpu-particles.record.2d.aa", |b| {
            time_recording(b, scene.get_or_insert_with(build), gpu);
        });
        criterion_case!(group, "gpu-particles.draw.2d.aa", |b| {
            time_draw(b, scene.get_or_insert_with(build), gpu);
        });
        criterion_case!(group, "gpu-particles.frame.2d.aa", |b| {
            time_passes(b, &mut scene.get_or_insert_with(build).app, gpu, |_| true);
        });
        criterion_case!(group, "gpu-particles.frame.2d.aa-baseline", |b| {
            let scene = scene.get_or_insert_with(build);
            scene.remove(gpu);
            time_passes(b, &mut scene.app, gpu, |_| true);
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
