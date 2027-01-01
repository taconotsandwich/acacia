//! Counts what floating bodies cost a game, driven through `WaterPlugin` and
//! the 3D physics solver one 60 Hz frame at a time. The same bodies falling
//! without water to carry them show what the solver takes of it.

use acacia_core::engine::ToScript;
use std::time::Duration;

use acacia_app::{App, DefaultPlugins, Time};
use acacia_benchmark_support::{Instructions, criterion_case};
use acacia_core::Entity;
use acacia_ecs::{DEFAULT_FIXED_DELTA_SECS, FixedTimestep, Transform3D};
use acacia_node::NodePlugin;
use acacia_physics3d::{Collider3D, ColliderShape3D, PhysicsWorld3D, Rigidbody3D};
use acacia_physics3d_rapier::PhysicsPlugin3D;
use acacia_water::{Buoyancy, WaterPlugin, WaterSurface};
use criterion::measurement::Measurement;
use criterion::{Bencher, Criterion, criterion_main};
use glam::Vec3;

/// Frames the bodies float for before a case counts.
const SETTLE_FRAMES: u64 = 60;
/// Frames a case counts.
const FRAMES: u64 = 4;
const RAFT: Vec3 = Vec3::new(2.0, 0.5, 2.0);

/// An ocean under the default wind, and `count` rafts of half its density on
/// it, too far apart to touch, which it carries when they are `buoyant`.
fn sea(count: usize, buoyant: bool) -> (App, Vec<Entity>) {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_plugin(NodePlugin);
    app.add_plugin(PhysicsPlugin3D);
    app.add_plugin(WaterPlugin);
    let ocean = app.world.spawn();
    app.world.insert(ocean, WaterSurface::default());
    app.world.insert(ocean, Transform3D::identity());
    app.world.insert(ocean, Transform3D::identity().to_world());
    let rafts = (0..count)
        .map(|index| {
            let position = Vec3::new((index % 10) as f32, 0.0, (index / 10) as f32) * 8.0;
            let transform = Transform3D::identity().with_local_position(position.to_script());
            let raft = app.world.spawn();
            app.world.insert(raft, transform);
            app.world.insert(raft, transform.to_world());
            app.world
                .insert(raft, Rigidbody3D::default().with_mass_override(Some(1_000.0)).unwrap());
            app.world.insert(
                raft,
                Collider3D::default()
                    .with_shape(ColliderShape3D::box_shape((RAFT * 0.5).to_script()))
                    .unwrap(),
            );
            app.world.insert(
                raft,
                Buoyancy::default()
                    .with_size(RAFT.to_script())
                    .unwrap()
                    .with_drag(4.0)
                    .unwrap(),
            );
            app.world.set_component_enabled::<Buoyancy>(raft, buoyant);
            raft
        })
        .collect();
    (app, rafts)
}

fn frame(app: &mut App) {
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
        .advance_seconds_before_schedule(DEFAULT_FIXED_DELTA_SECS);
    app.update();
}

/// Count [`FRAMES`] of `count` rafts, afloat or, without buoyancy, falling
/// through the water.
fn count_rafts(b: &mut Bencher<'_, Instructions>, count: usize, buoyant: bool) {
    let (mut app, rafts) = sea(count, buoyant);
    for _ in 0..SETTLE_FRAMES {
        frame(&mut app);
    }
    b.iter_custom(|iterations| {
        for _ in 0..iterations {
            let steps = app.world.resource::<FixedTimestep>().tick_count;
            Instructions.start();
            for _ in 0..FRAMES {
                frame(&mut app);
            }
            Instructions.end(());
            assert_eq!(app.world.resource::<FixedTimestep>().tick_count, steps + FRAMES);
            let physics = app.world.resource::<PhysicsWorld3D>();
            for &raft in &rafts {
                let (position, _) = physics.body_pose(raft).expect("a raft has a body");
                assert_eq!(position.y > -2.0, buoyant, "a raft is at {position}");
            }
        }
        Duration::ZERO
    });
}

fn benchmark_suite(c: &mut Criterion<Instructions>) {
    criterion_case!(c, "water-buoyancy.floating.1", |b| count_rafts(b, 1, true));
    criterion_case!(c, "water-buoyancy.floating.100", |b| count_rafts(b, 100, true));
    criterion_case!(c, "water-buoyancy.falling.100", |b| count_rafts(b, 100, false));
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
