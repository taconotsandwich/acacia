//! Instruction counts for what a game pays 3D physics for, driven through
//! `PhysicsPlugin3D` one 60 Hz frame at a time, so every frame runs one
//! fixed step with the engine's systems around the solver.
//!
//! The counts are the same on any number of cores: `acacia-ecs` and
//! `rapier3d` are built without their `parallel` features, so systems and
//! solver run on the thread that drives the frame. [`assert_one_thread`]
//! fails a case that started another.

use std::hint::black_box;

use acacia_app::{App, DefaultPlugins, Time};
use acacia_benchmark_support::{Instructions, criterion_case, criterion_parameterized_cases};
use acacia_core::{BodyType, Entity, PhysicsEventPhase, Vector3};
use acacia_ecs::{
    Active, DEFAULT_FIXED_DELTA_SECS, EventReader, FixedTimestep, Phase, Query, ResMut, Resource, Transform3D,
};
use acacia_node::NodePlugin;
use acacia_physics_core::CharacterMotionBuffer3D;
use acacia_physics3d::{
    CharacterController3D, Collider3D, ColliderShape3D, CollisionEvent3D, PhysicsQueryFilter3D, PhysicsWorld3D,
    Rigidbody3D, TriggerEvent3D,
};
use acacia_physics3d_rapier::PhysicsPlugin3D;
use criterion::{Criterion, criterion_main};

/// Frames a case counts. Several, so that a frame in which the broad phase
/// happens to rebuild a part of its tree does not decide the count.
const FRAMES: u64 = 10;
/// Frames a scene gets to come to rest.
const SETTLE_LIMIT: usize = 600;
const STACK_HEIGHT: usize = 5;
const STACK_SPACING: f32 = 1.5;
const FLOOR_MARGIN: f32 = 20.0;

fn game() -> App {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_plugin(NodePlugin);
    app.add_plugin(PhysicsPlugin3D);
    app
}

fn frame(app: &mut App) {
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
        .advance_seconds_before_schedule(DEFAULT_FIXED_DELTA_SECS);
    app.update();
}

fn frames(app: &mut App, count: u64) {
    for _ in 0..count {
        frame(app);
    }
}

fn fixed_steps(app: &App) -> u64 {
    app.world.resource::<FixedTimestep>().tick_count
}

fn sleeping(app: &App) -> usize {
    app.world.resource::<PhysicsWorld3D>().sleeping_body_count()
}

fn body_position(app: &App, entity: Entity) -> Vector3 {
    let physics = app.world.resource::<PhysicsWorld3D>();
    physics.body_pose(entity).expect("the body is built").0
}

/// The place on the ground of `index`, on a square grid of `count` places.
fn on_grid(index: usize, count: usize, spacing: f32) -> Vector3 {
    let side = grid_side(count);
    Vector3::new((index % side) as f32, 0.0, (index / side) as f32) * spacing
}

fn grid_side(count: usize) -> usize {
    (count as f32).sqrt().ceil() as usize
}

fn cuboid(half_extents: Vector3) -> Collider3D {
    Collider3D::default()
        .with_shape(ColliderShape3D::box_shape(half_extents))
        .unwrap()
}

fn crate_collider() -> Collider3D {
    cuboid(Vector3::splat(0.5))
}

fn place(app: &mut App, position: Vector3) -> Entity {
    let entity = app.world.spawn();
    let transform = Transform3D::identity().with_local_position(position);
    app.world.insert(entity, transform);
    app.world.insert(entity, transform.to_world());
    entity
}

fn spawn_body(app: &mut App, body_type: BodyType, collider: Collider3D, position: Vector3) -> Entity {
    let entity = place(app, position);
    app.world
        .insert(entity, Rigidbody3D::default().with_body_type(body_type));
    app.world.insert(entity, collider);
    entity
}

/// Static ground under a grid of `count` places, with a margin around it and
/// its top at y = 0.
fn spawn_floor(app: &mut App, count: usize, spacing: f32) {
    let half_width = grid_side(count) as f32 * spacing / 2.0;
    let half_extents = Vector3::new(half_width + FLOOR_MARGIN, 0.5, half_width + FLOOR_MARGIN);
    let position = Vector3::new(half_width, -half_extents.y, half_width);
    spawn_body(app, BodyType::Static, cuboid(half_extents), position);
}

/// `count` dynamic crates in stacks of [`STACK_HEIGHT`], a hair above each
/// other and the floor, so they land within the first frames.
fn stacks(count: usize) -> App {
    let mut app = game();
    let stacks = count / STACK_HEIGHT;
    spawn_floor(&mut app, stacks, STACK_SPACING);
    for index in 0..count {
        let (stack, level) = (index / STACK_HEIGHT, index % STACK_HEIGHT);
        let position = on_grid(stack, stacks, STACK_SPACING) + Vector3::UNIT_Y * (0.505 + level as f32 * 1.005);
        spawn_body(&mut app, BodyType::Dynamic, crate_collider(), position);
    }
    app
}

/// `count` pieces of a level that never move and touch nothing: every other
/// one a static body, the rest colliders without a body of their own.
fn level(count: usize) -> App {
    let mut app = game();
    for index in 0..count {
        let position = on_grid(index, count, STACK_SPACING);
        if index % 2 == 0 {
            spawn_body(&mut app, BodyType::Static, crate_collider(), position);
        } else {
            let piece = place(&mut app, position);
            app.world.insert(piece, crate_collider());
        }
    }
    app
}

fn settle(app: &mut App, count: usize) {
    for _ in 0..SETTLE_LIMIT {
        frame(app);
        if sleeping(app) == count {
            return;
        }
    }
    panic!("{} of {count} bodies came to rest", sleeping(app));
}

/// Where the game's platforms go: every kinematic body moves on each frame.
fn move_platforms(mut bodies: Query<(&Rigidbody3D, &mut Transform3D), Active>) {
    for (body, mut transform) in bodies.iter_mut() {
        if body.body_type() == BodyType::Kinematic {
            let position = transform.local_position();
            transform.set_local_position(position + Vector3::UNIT_X * 0.02);
        }
    }
}

/// `count` bodies on the move that touch nothing: every other one is a
/// platform the game moves, the rest fall.
fn moving_bodies(count: usize) -> (App, Vec<Entity>) {
    let mut app = game();
    app.add_system(Phase::Update, move_platforms);
    let bodies = (0..count)
        .map(|index| {
            let (body_type, height) = if index % 2 == 0 {
                (BodyType::Kinematic, 0.0)
            } else {
                (BodyType::Dynamic, 100.0)
            };
            let position = on_grid(index, count, STACK_SPACING) + Vector3::UNIT_Y * height;
            spawn_body(&mut app, body_type, crate_collider(), position)
        })
        .collect();
    (app, bodies)
}

#[derive(Default)]
struct Seen {
    collisions: u64,
    triggers: u64,
}

impl Resource for Seen {}

fn read_physics_events(
    collisions: EventReader<CollisionEvent3D>,
    triggers: EventReader<TriggerEvent3D>,
    mut seen: ResMut<Seen>,
) {
    for event in collisions.read() {
        seen.collisions += u64::from(!event.contacts().is_empty());
    }
    for event in triggers.read() {
        seen.triggers += u64::from(event.phase == PhysicsEventPhase::Stay);
    }
}

/// `count` crates landed on the floor and still awake, each inside a trigger
/// volume of its own, with a game system that reads both event streams. A
/// crate asleep would send no event.
fn crates_in_triggers(count: usize) -> App {
    let mut app = game();
    app.add_resource(Seen::default());
    app.add_system(Phase::Update, read_physics_events);
    spawn_floor(&mut app, count, 2.0);
    for index in 0..count {
        let position = on_grid(index, count, 2.0) + Vector3::UNIT_Y * 0.505;
        spawn_body(&mut app, BodyType::Dynamic, crate_collider(), position);
        let trigger = place(&mut app, position);
        app.world
            .insert(trigger, cuboid(Vector3::splat(0.75)).with_is_trigger(true));
    }
    frames(&mut app, FRAMES);
    app
}

fn spawn_wave(app: &mut App, count: usize) -> Vec<Entity> {
    (0..count)
        .map(|index| {
            let position = on_grid(index, count, STACK_SPACING) + Vector3::UNIT_Y * 0.5;
            spawn_body(app, BodyType::Dynamic, crate_collider(), position)
        })
        .collect()
}

/// `count` characters on a grid, each at its own distance from a curb it
/// steps onto, so some climb on every frame while the others walk. Each
/// comes with the place it starts from.
fn characters(count: usize) -> (App, Vec<(Entity, Vector3)>) {
    const LANE: f32 = 5.0;
    let mut app = game();
    spawn_floor(&mut app, count, LANE);
    let characters = (0..count)
        .map(|index| {
            let start = on_grid(index, count, LANE);
            let curb = start + Vector3::new(1.5 + (index % 10) as f32 * 0.05, 0.1, 0.0);
            spawn_body(&mut app, BodyType::Static, cuboid(Vector3::new(0.5, 0.1, 0.5)), curb);
            let character = place(&mut app, start + Vector3::UNIT_Y * 0.82);
            app.world.insert(character, CharacterController3D::default());
            (character, start)
        })
        .collect();
    (app, characters)
}

fn walk(app: &mut App, characters: &[(Entity, Vector3)], count: u64) {
    for _ in 0..count {
        {
            let mut motions = app.world.resource_mut::<CharacterMotionBuffer3D>();
            for &(character, _) in characters {
                motions.move_by(character, Vector3::new(0.05, -0.02, 0.0));
            }
        }
        frame(app);
    }
}

fn step_cases(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("physics3d/step");
    criterion_parameterized_cases!(
        group,
        [
            ("physics3d.step.resting.500", 500_usize),
            ("physics3d.step.resting.5000", 5_000_usize),
        ],
        |b, &count: &usize| {
            let mut app = stacks(count);
            settle(&mut app, count);
            let before = fixed_steps(&app);
            b.iter(|| frames(&mut app, FRAMES));
            assert_eq!(fixed_steps(&app) - before, FRAMES);
            assert_eq!(sleeping(&app), count, "a resting body woke up");
        },
    );
    criterion_case!(group, "physics3d.step.static.5000", |b| {
        const COUNT: usize = 5_000;
        let mut app = level(COUNT);
        frames(&mut app, FRAMES);
        let before = fixed_steps(&app);
        b.iter(|| frames(&mut app, FRAMES));
        assert_eq!(fixed_steps(&app) - before, FRAMES);
        let physics = app.world.resource::<PhysicsWorld3D>();
        assert_eq!(physics.body_count(), COUNT, "every piece of the level has its body");
        assert_eq!(
            physics.collider_count(),
            COUNT,
            "every piece of the level has its collider"
        );
    });
    criterion_parameterized_cases!(
        group,
        [
            ("physics3d.step.contacts.500", 500_usize),
            ("physics3d.step.contacts.5000", 5_000_usize),
        ],
        |b, &count: &usize| {
            let mut app = stacks(count);
            frames(&mut app, FRAMES);
            let before = fixed_steps(&app);
            b.iter(|| frames(&mut app, FRAMES));
            assert_eq!(fixed_steps(&app) - before, FRAMES);
            assert_eq!(sleeping(&app), 0, "a body fell asleep in the measured frames");
            let touching = app
                .world
                .read_events::<CollisionEvent3D>()
                .map_or(0, |events| events.len());
            assert_eq!(touching, count, "every crate stands on one other or the floor");
        },
    );
    criterion_case!(group, "physics3d.step.moving.1000", |b| {
        let (mut app, bodies) = moving_bodies(1_000);
        frames(&mut app, FRAMES);
        let before: Vec<_> = bodies.iter().map(|&body| body_position(&app, body)).collect();
        b.iter(|| frames(&mut app, FRAMES));
        for (&body, before) in bodies.iter().zip(before) {
            let moved = body_position(&app, body) - before;
            assert!(moved.x > 0.1 || moved.y < -0.1, "a body stood still: {moved}");
        }
    });
    criterion_case!(group, "physics3d.step.respawn.1000", |b| {
        const COUNT: usize = 1_000;
        let mut app = game();
        spawn_floor(&mut app, COUNT, STACK_SPACING);
        let old = spawn_wave(&mut app, COUNT);
        frames(&mut app, FRAMES);
        for &entity in &old {
            app.world.despawn(entity);
        }
        let new = spawn_wave(&mut app, COUNT);
        b.iter(|| frame(&mut app));
        let physics = app.world.resource::<PhysicsWorld3D>();
        assert_eq!(physics.body_count(), COUNT + 1);
        assert!(old.iter().all(|&entity| !physics.has_body(entity)));
        assert!(new.iter().all(|&entity| physics.has_body(entity)));
    });
    criterion_case!(group, "physics3d.step.events.1000", |b| {
        const COUNT: usize = 1_000;
        let mut app = crates_in_triggers(COUNT);
        *app.world.resource_mut::<Seen>() = Seen::default();
        b.iter(|| frames(&mut app, FRAMES));
        let seen = app.world.resource::<Seen>();
        assert_eq!(sleeping(&app), 0, "a crate fell asleep in the measured frames");
        assert_eq!(seen.collisions, COUNT as u64 * FRAMES);
        assert_eq!(seen.triggers, COUNT as u64 * FRAMES);
    });
    criterion_case!(group, "physics3d.step.characters.100", |b| {
        let (mut app, characters) = characters(100);
        walk(&mut app, &characters, FRAMES);
        b.iter(|| walk(&mut app, &characters, FRAMES));
        let mut climbed = 0;
        for &(character, start) in &characters {
            let controller = app
                .world
                .get_component::<CharacterController3D>(character)
                .expect("a character keeps its controller");
            assert!(controller.is_grounded(), "a character left the ground");
            let transform = app
                .world
                .get_component::<Transform3D>(character)
                .expect("a character keeps its transform");
            let walked = transform.local_position() - start;
            assert!(walked.x > 0.5, "a character stood still at {walked}");
            climbed += usize::from(walked.y > 0.9);
        }
        assert!(climbed > 0, "no character stepped onto its curb");
    });
    group.finish();
}

fn query_cases(c: &mut Criterion<Instructions>) {
    const BODIES: usize = 1_000;
    const QUERIES: usize = 1_000;
    const STACKS: usize = BODIES / STACK_HEIGHT;
    /// Where a query of the batch is made: a few over each stack.
    fn over_stacks(index: usize) -> Vector3 {
        on_grid(index % STACKS, STACKS, STACK_SPACING)
    }
    let mut group = c.benchmark_group("physics3d/query");
    criterion_case!(group, "physics3d.query.raycast.1000", |b| {
        let mut app = stacks(BODIES);
        settle(&mut app, BODIES);
        let direction = Vector3::new(0.3, -1.0, 0.2).normalize();
        let mut hits = 0;
        let physics = app.world.resource::<PhysicsWorld3D>();
        b.iter(|| {
            hits = (0..QUERIES)
                .filter_map(|index| {
                    let origin = over_stacks(index) + Vector3::UNIT_Y * 20.0;
                    black_box(physics.raycast(origin, direction, 100.0, PhysicsQueryFilter3D::default()))
                })
                .count();
        });
        assert_eq!(hits, QUERIES, "every ray ends on a crate or the floor");
    });
    criterion_case!(group, "physics3d.query.overlap.1000", |b| {
        let mut app = stacks(BODIES);
        settle(&mut app, BODIES);
        let mut reached = 0;
        let physics = app.world.resource::<PhysicsWorld3D>();
        b.iter(|| {
            reached = (0..QUERIES)
                .filter(|&index| {
                    let center = over_stacks(index) + Vector3::UNIT_Y * ((index / STACKS) as f32 + 0.5);
                    let found = physics.overlap_sphere(center, 1.5, PhysicsQueryFilter3D::default());
                    !black_box(found).is_empty()
                })
                .count();
        });
        assert_eq!(reached, QUERIES, "every sphere reaches a stack");
    });
    group.finish();
}

/// Work shared out to a pool would be split by the number of cores, and so
/// would its count. A pool's threads outlive the work, so they show here.
fn assert_one_thread() {
    let threads = std::fs::read_dir("/proc/self/task").expect("Linux lists the threads of a process");
    assert_eq!(threads.count(), 1, "the frames ran on a worker pool");
}

fn benchmark_suite(c: &mut Criterion<Instructions>) {
    step_cases(c);
    query_cases(c);
    assert_one_thread();
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
