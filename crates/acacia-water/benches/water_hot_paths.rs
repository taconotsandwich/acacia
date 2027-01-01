//! Counts what water costs the CPU: raising the waves of a surface, moving
//! them to a moment, asking where the surface is, and a frame of a game whose
//! water nobody asks about.

use acacia_core::Vector2;
use acacia_core::engine::{ToScript, script_slice};
use std::hint::black_box;
use std::time::Duration;

use acacia_app::{App, DefaultPlugins, Time};
use acacia_benchmark_support::{Instructions, criterion_case};
use acacia_ecs::{DEFAULT_FIXED_DELTA_SECS, FixedTimestep, Transform3D};
use acacia_node::NodePlugin;
use acacia_water::{
    CPU_RESOLUTION, OCEAN_CASCADES, PHYSICAL_CASCADE_COUNT, SurfaceWaves, Water, WaterKind, WaterPlugin, WaterSurface,
    WaveField, WaveSpectrum,
};
use criterion::measurement::Measurement;
use criterion::{Bencher, Criterion, criterion_main};
use glam::{Vec2, Vec3};

const SEED: u64 = 7;
/// Frames a case counts, each of which moves the waves by one fixed step.
const FRAMES: u64 = 4;

/// The sea a surface raises with its default wind of 8 m/s over 100 km.
fn spectrum() -> WaveSpectrum {
    WaveSpectrum::new(8.0, Vec2::X, 100_000.0)
}

fn physical_field(resolution: usize) -> WaveField {
    WaveField::with_resolution(
        &spectrum(),
        &OCEAN_CASCADES[..PHYSICAL_CASCADE_COUNT],
        1.0,
        SEED,
        resolution,
    )
}

/// A game with `surfaces` in its world, after its first fixed step.
fn game(surfaces: impl IntoIterator<Item = (WaterSurface, Vec3)>) -> App {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_plugin(NodePlugin);
    app.add_plugin(WaterPlugin);
    for (surface, position) in surfaces {
        let entity = app.world.spawn();
        let transform = Transform3D::identity().with_local_position(position.to_script());
        app.world.insert(entity, surface);
        app.world.insert(entity, transform);
        app.world.insert(entity, transform.to_world());
    }
    frame(&mut app);
    app
}

fn frame(app: &mut App) {
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
        .advance_seconds_before_schedule(DEFAULT_FIXED_DELTA_SECS);
    app.update();
}

/// Positions spread over 200 m, no two in the same place of a wave.
fn positions(count: usize) -> Vec<Vec3> {
    (0..count)
        .map(|index| {
            let along = index as f32 * 0.618_034;
            Vec3::new(along.fract() * 200.0, 0.0, index as f32 / count as f32 * 200.0)
        })
        .collect()
}

fn count_samples(b: &mut Bencher<'_, Instructions>, count: usize) {
    let app = game([(WaterSurface::default(), Vec3::ZERO)]);
    let water = app.world.resource::<Water>();
    let positions = positions(count);
    let mut samples = Vec::with_capacity(count);
    b.iter(|| {
        samples.clear();
        water.sample_many_into(black_box(script_slice(&positions)), &mut samples)
    });
    let heights: Vec<f32> = samples.iter().flatten().map(|sample| sample.height).collect();
    assert_eq!(heights.len(), count, "the ocean covers every position");
    assert!(heights.iter().any(|height| height.abs() > 0.01), "the waves are raised");
}

/// Count [`FRAMES`] of a game with `surfaces` and nothing that asks about
/// them.
fn count_frames(b: &mut Bencher<'_, Instructions>, surfaces: Vec<(WaterSurface, Vec3)>) {
    let probe = surfaces.first().map(|&(_, position)| position);
    let mut app = game(surfaces);
    let height = |app: &App| {
        let water = app.world.resource::<Water>();
        probe.map(|position| {
            water
                .try_sample(position.to_script())
                .expect("water over the probe")
                .height
        })
    };
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            let steps = app.world.resource::<FixedTimestep>().tick_count;
            let before = height(&app);
            Instructions.start();
            for _ in 0..FRAMES {
                frame(&mut app);
            }
            Instructions.end(());
            assert_eq!(app.world.resource::<FixedTimestep>().tick_count, steps + FRAMES);
            assert!(before.is_none() || height(&app) != before, "the waves move");
        }
        Duration::ZERO
    });
}

/// `count` lakes of 2 km, side by side in a wind of 15 m/s, which raises
/// waves across them that are long enough for a height query to see.
fn lakes(count: u32) -> Vec<(WaterSurface, Vec3)> {
    let lake = |index| {
        let surface = WaterSurface::default()
            .with_kind(WaterKind::Lake)
            .with_footprint(Vector2::splat(2_000.0))
            .unwrap()
            .with_wind_speed(15.0)
            .unwrap()
            .with_seed(index);
        (surface, Vec3::X * (index as f32 * 3_000.0))
    };
    (0..count).map(lake).collect()
}

fn benchmark_suite(c: &mut Criterion<Instructions>) {
    criterion_case!(c, "water.surface-new.1", |b| {
        b.iter(|| SurfaceWaves::new(black_box(&spectrum()), 1.0, SEED));
        assert!(SurfaceWaves::new(&spectrum(), 1.0, SEED).model_error() > 0.0);
    });
    criterion_case!(c, "water.field-new.64", |b| {
        b.iter(|| physical_field(black_box(CPU_RESOLUTION)));
    });
    criterion_case!(c, "water.field-new.128", |b| b.iter(|| physical_field(black_box(128))));
    criterion_case!(c, "water.field-evaluate.64", |b| {
        let field = physical_field(CPU_RESOLUTION);
        b.iter(|| field.evaluate(black_box(1.25)));
        let raised = field.evaluate(1.25).displacement(Vec2::new(3.0, 5.0));
        assert!(raised.length() > 0.01, "the waves are raised");
    });
    criterion_case!(c, "water.sample.1", |b| count_samples(b, 1));
    criterion_case!(c, "water.sample.100", |b| count_samples(b, 100));
    criterion_case!(c, "water.sample.1000", |b| count_samples(b, 1_000));
    criterion_case!(c, "water.frame.no-water", |b| count_frames(b, Vec::new()));
    criterion_case!(c, "water.frame.1-ocean", |b| {
        count_frames(b, vec![(WaterSurface::default(), Vec3::ZERO)]);
    });
    criterion_case!(c, "water.frame.8-lakes", |b| count_frames(b, lakes(8)));
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
