//! What the CPU does for a 3D frame, counted: preparing its lights, and
//! drawing objects that share a material or each override it.

use std::collections::HashSet;
use std::ops::RangeInclusive;
use std::time::Duration;

use acacia_app::{App, FrameExecution};
use acacia_benchmark_support::{Instructions, criterion_case};
use acacia_ecs::{Entity, IntoSystem, System, WorldTransform3D};
use acacia_gpu::{FrameUploadBatch, GpuDevice, TextureStore};
use acacia_light3d::{DirectionalLight3D, PointLight3D, SpotLight3D};
use acacia_material::light_buffer::LightBuffer3D;
use acacia_material::{DrawLists, prepare_lights};
use acacia_render::{FrameTarget, FrameTargetDescriptor};
use acacia_render3d::ObjectUniformTable;
use criterion::measurement::Measurement;
use criterion::{Bencher, Criterion};
use glam::{Quat, Vec2, Vec3};

mod frame_device;
#[allow(dead_code, reason = "the scenes serve several benchmarks, and each draws its own")]
mod render_pass_scenes;

use render_pass_scenes as scenes;

const OBJECTS: usize = 1_000;
/// Runs of the light system a case counts, after a few it does not. What a run
/// allocates costs more or less with the blocks the last frame freed, which
/// differ from process to process.
const COUNTED_RUNS: u32 = 16;
const WARM_RUNS: u32 = 4;

fn pipelines_built(gpu: &GpuDevice) -> (u64, u64) {
    let statistics = gpu.pipeline_cache().statistics();
    (statistics.render_builds, statistics.compute_builds)
}

/// `cubes` white cubes in the view, drawn to a target that can be read.
fn cubes_app(gpu: &GpuDevice, cubes: usize) -> App {
    let mut app = scenes::opaque_scene(gpu, cubes);
    let target = FrameTargetDescriptor::game_view(scenes::WIDTH, scenes::HEIGHT)
        .with_debug_readback()
        .create(gpu, &mut app.world.resource_mut::<TextureStore>());
    app.world.insert_resource(target);
    app
}

/// Draw frames until the scene's pipelines are built and its uploads done, and
/// assert that the last one drew the cubes: `share` of the picture shows their
/// lit faces, which are green among other colors, and the rest is the camera's
/// red or black.
fn settle(app: &mut App, gpu: &GpuDevice, share: RangeInclusive<f64>) {
    for _ in 0..3 {
        app.run_frame(FrameExecution::UpdateAndRender);
        gpu.poll_wait().expect("the warm-up frame completes");
    }
    let picture = frame_device::read_frame(app, gpu);
    let pixels = picture.as_chunks::<4>().0;
    let lit = pixels.iter().filter(|pixel| pixel[1] > 8).count() as f64 / pixels.len() as f64;
    assert!(
        share.contains(&lit),
        "the cubes light {lit:.4} of the picture, want {share:?}"
    );
}

fn assert_rendered(app: &App) {
    app.world
        .resource::<FrameTarget>()
        .render_result()
        .expect("the counted frame renders");
}

/// Where lamp `index` of a square of `side` by `side` stands before the cube,
/// `step` metres along its way.
fn lamp(index: u32, side: u32, step: f32) -> WorldTransform3D {
    let cell = Vec2::new((index % side) as f32, (index / side) as f32);
    let centre = (cell + 0.5) * (32.0 / side as f32) - 16.0;
    acacia_ecs::engine::world_transform_3d(
        centre.extend(18.0) + step * Vec3::X,
        Quat::from_rotation_x(0.3),
        Vec3::ONE,
    )
}

/// Count [`COUNTED_RUNS`] of the system that packs `count` lights for the GPU,
/// half of them point and half spot lights. With `moved` each light moves
/// before each run.
fn count_lights(b: &mut Bencher<'_, Instructions>, gpu: &GpuDevice, count: u32, moved: bool) {
    let mut app = cubes_app(gpu, 1);
    let side = count.isqrt();
    let lamps: Vec<Entity> = (0..count)
        .map(|index| {
            let entity = app.world.spawn();
            // Bright enough to show under the camera's daylight exposure.
            if index % 2 == 0 {
                let light = PointLight3D::default().with_intensity(1.0e7);
                app.world
                    .add_component(entity, light.expect("a valid light").with_casts_shadows(false));
            } else {
                let light = SpotLight3D::default().with_intensity(1.0e7);
                app.world
                    .add_component(entity, light.expect("a valid light").with_casts_shadows(false));
            }
            app.world.add_component(entity, lamp(index, side, 0.0));
            entity
        })
        .collect();
    settle(&mut app, gpu, 0.4..=0.7);
    assert_eq!(app.world.resource::<LightBuffer3D>().count, count);

    let mut system = prepare_lights.into_system();
    system.initialize(&mut app.world);
    let pending = |app: &App| app.world.resource::<FrameUploadBatch>().pending_write_count();
    let step_to = |app: &mut App, step| {
        for (index, &entity) in (0..).zip(&lamps).filter(|_| moved) {
            *app.world.get_component_mut::<WorldTransform3D>(entity).expect("a lamp") = lamp(index, side, step);
        }
    };
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            for run in 0..WARM_RUNS + COUNTED_RUNS {
                let counted = run >= WARM_RUNS;
                step_to(&mut app, ((run + 1) % 2) as f32);
                let before = pending(&app);
                if counted {
                    Instructions.start();
                }
                system.run(&mut app.world);
                if counted {
                    Instructions.end(());
                }
                assert_eq!(app.world.resource::<LightBuffer3D>().count, count);
                assert_eq!(
                    pending(&app) - before,
                    usize::from(moved),
                    "the lights are uploaded when they moved, and only then"
                );
            }
            // The frame sends the uploads the system queued.
            app.run_frame(FrameExecution::UpdateAndRender);
            gpu.poll_wait().expect("the frame completes");
            assert_rendered(&app);
        }
        Duration::ZERO
    });
}

/// Count whole frames of [`OBJECTS`] still cubes of one mesh, which share one
/// material or, with `overridden`, each override its base color.
fn count_objects(b: &mut Bencher<'_, Instructions>, gpu: &GpuDevice, overridden: bool) {
    let mut app = cubes_app(gpu, OBJECTS);
    let sun = app.world.spawn();
    app.world
        .add_component(sun, DirectionalLight3D::default().with_casts_shadows(false));
    app.world.add_component(sun, WorldTransform3D::default());
    if overridden {
        scenes::overrides::override_base_color(&mut app, 1);
    }
    settle(&mut app, gpu, 0.25..=0.29);
    let built = pipelines_built(gpu);
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            Instructions.start();
            app.run_frame(FrameExecution::UpdateAndRender);
            Instructions.end(());
            gpu.poll_wait().expect("the frame completes");
            assert_rendered(&app);
            let lists = app.world.resource::<DrawLists>();
            let materials: HashSet<_> = lists
                .gbuffer
                .iter()
                .map(|draw| draw.material_bind_groups.gbuffer.expect("a bound material"))
                .collect();
            assert_eq!(lists.gbuffer.len(), OBJECTS, "every object is drawn");
            assert_eq!(
                materials.len(),
                1,
                "uniform-only overrides share one material bind group"
            );
            assert_eq!(
                app.world.resource::<ObjectUniformTable>().len(),
                if overridden { OBJECTS } else { 0 },
                "every overridden object holds a slot in the shared override table"
            );
        }
        assert_eq!(pipelines_built(gpu), built, "a counted frame built a pipeline");
        Duration::ZERO
    });
}

fn benchmark_suite(c: &mut Criterion<Instructions>) {
    let gpu = frame_device::gpu_or_exit();
    frame_device::record_adapter(&gpu);
    let mut group = c.benchmark_group("render3d-frame");
    group.sample_size(10);
    criterion_case!(group, "render3d-frame.lights-still.16", |b| {
        count_lights(b, &gpu, 16, false);
    });
    criterion_case!(group, "render3d-frame.lights-still.256", |b| {
        count_lights(b, &gpu, 256, false);
    });
    criterion_case!(group, "render3d-frame.lights-moved.16", |b| {
        count_lights(b, &gpu, 16, true);
    });
    criterion_case!(group, "render3d-frame.lights-moved.256", |b| {
        count_lights(b, &gpu, 256, true);
    });
    criterion_case!(group, "render3d-frame.objects-shared.1000", |b| {
        count_objects(b, &gpu, false);
    });
    criterion_case!(group, "render3d-frame.objects-overridden.1000", |b| {
        count_objects(b, &gpu, true);
    });
    group.finish();
    gpu.poll_and_destroy().expect("destroy benchmark GPU after completion");
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
fn main() {
    frame_device::run(benches);
}
