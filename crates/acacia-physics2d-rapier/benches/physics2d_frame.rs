//! Instruction counts for what a game pays 2D physics for, driven through
//! `PhysicsPlugin2D` one 60 Hz frame at a time, so every frame runs one
//! fixed step with the engine's systems around the solver.
//!
//! The counts are the same on any number of cores: `acacia-ecs` and
//! `rapier2d` are built without their `parallel` features, so systems and
//! solver run on the thread that drives the frame. [`assert_one_thread`]
//! fails a case that started another.

use std::hint::black_box;

use acacia_app::{App, DefaultPlugins, Time};
use acacia_benchmark_support::{Instructions, criterion_case, criterion_parameterized_cases};
use acacia_core::{BodyType, Entity, PhysicsEventPhase, Vector2};
use acacia_ecs::{
    Active, DEFAULT_FIXED_DELTA_SECS, EventReader, FixedTimestep, Phase, Query, ResMut, Resource, Transform2D,
};
use acacia_node::NodePlugin;
use acacia_physics_core::CharacterMotionBuffer2D;
use acacia_physics2d::{
    CharacterController2D, Collider2D, ColliderShape2D, CollisionEvent2D, PhysicsQueryFilter2D, PhysicsWorld2D,
    PhysicsWorlds2D, Rigidbody2D, TriggerEvent2D, WorldId2D,
};
use acacia_physics2d_rapier::PhysicsPlugin2D;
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
    app.add_plugin(PhysicsPlugin2D);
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

fn with_physics<T>(app: &App, read: impl FnOnce(&PhysicsWorld2D) -> T) -> T {
    let worlds = app.world.resource::<PhysicsWorlds2D>();
    read(worlds.get(WorldId2D(0)).expect("the plugin creates world 0"))
}

fn sleeping(app: &App) -> usize {
    with_physics(app, PhysicsWorld2D::sleeping_body_count)
}

fn body_position(app: &App, entity: Entity) -> Vector2 {
    with_physics(app, |world| world.body_pose(entity).expect("the body is built").0)
}

fn rectangle(half_extents: Vector2) -> Collider2D {
    Collider2D::default()
        .with_shape(ColliderShape2D::box_shape(half_extents))
        .unwrap()
}

fn crate_collider() -> Collider2D {
    rectangle(Vector2::splat(0.5))
}

fn place(app: &mut App, position: Vector2) -> Entity {
    let entity = app.world.spawn();
    let transform = Transform2D::identity().with_local_position(position);
    app.world.insert(entity, transform);
    app.world.insert(entity, transform.to_world());
    entity
}

fn spawn_body(app: &mut App, body_type: BodyType, collider: Collider2D, position: Vector2) -> Entity {
    let entity = place(app, position);
    app.world
        .insert(entity, Rigidbody2D::default().with_body_type(body_type));
    app.world.insert(entity, collider);
    entity
}

/// Static ground from x = 0 to `width` with a margin on both sides, its top
/// at `height`.
fn spawn_floor(app: &mut App, width: f32, height: f32) {
    let half_extents = Vector2::new(width / 2.0 + FLOOR_MARGIN, 0.5);
    let position = Vector2::new(width / 2.0, height - half_extents.y);
    spawn_body(app, BodyType::Static, rectangle(half_extents), position);
}

/// `count` dynamic crates in stacks of [`STACK_HEIGHT`], a hair above each
/// other and the floor, so they land within the first frames.
fn stacks(count: usize) -> App {
    let mut app = game();
    spawn_floor(&mut app, (count / STACK_HEIGHT) as f32 * STACK_SPACING, 0.0);
    for index in 0..count {
        let (stack, level) = (index / STACK_HEIGHT, index % STACK_HEIGHT);
        let position = Vector2::new(stack as f32 * STACK_SPACING, 0.505 + level as f32 * 1.005);
        spawn_body(&mut app, BodyType::Dynamic, crate_collider(), position);
    }
    app
}

/// `count` pieces of a level that never move and touch nothing: every other
/// one a static body, the rest colliders without a body of their own.
fn level(count: usize) -> App {
    let mut app = game();
    for index in 0..count {
        let position = Vector2::new(index as f32 * STACK_SPACING, 0.0);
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
fn move_platforms(mut bodies: Query<(&Rigidbody2D, &mut Transform2D), Active>) {
    for (body, mut transform) in bodies.iter_mut() {
        if body.body_type() == BodyType::Kinematic {
            let position = transform.local_position();
            transform.set_local_position(position + Vector2::new(0.02, 0.0));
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
            let position = Vector2::new(index as f32 * STACK_SPACING, height);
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
    collisions: EventReader<CollisionEvent2D>,
    triggers: EventReader<TriggerEvent2D>,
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
    spawn_floor(&mut app, count as f32 * 2.0, 0.0);
    for index in 0..count {
        let position = Vector2::new(index as f32 * 2.0, 0.505);
        spawn_body(&mut app, BodyType::Dynamic, crate_collider(), position);
        let trigger = place(&mut app, position);
        app.world
            .insert(trigger, rectangle(Vector2::splat(0.75)).with_is_trigger(true));
    }
    frames(&mut app, FRAMES);
    app
}

fn spawn_wave(app: &mut App, count: usize) -> Vec<Entity> {
    (0..count)
        .map(|index| {
            let position = Vector2::new(index as f32 * STACK_SPACING, 0.5);
            spawn_body(app, BodyType::Dynamic, crate_collider(), position)
        })
        .collect()
}

/// `count` characters on storeys of ten, each at its own distance from a
/// curb it steps onto, so some climb on every frame while the others walk.
/// Each comes with the place it starts from.
fn characters(count: usize) -> (App, Vec<(Entity, Vector2)>) {
    const ROW: usize = 10;
    const LANE: f32 = 5.0;
    const STOREY: f32 = 10.0;
    let mut app = game();
    for storey in 0..count.div_ceil(ROW) {
        spawn_floor(&mut app, ROW as f32 * LANE, storey as f32 * STOREY);
    }
    let characters = (0..count)
        .map(|index| {
            let (column, storey) = (index % ROW, index / ROW);
            let start = Vector2::new(column as f32 * LANE, storey as f32 * STOREY);
            let curb = start + Vector2::new(1.5 + column as f32 * 0.05, 0.1);
            spawn_body(&mut app, BodyType::Static, rectangle(Vector2::new(0.5, 0.1)), curb);
            let character = place(&mut app, start + Vector2::UNIT_Y * 0.82);
            app.world.insert(character, CharacterController2D::default());
            (character, start)
        })
        .collect();
    (app, characters)
}

fn walk(app: &mut App, characters: &[(Entity, Vector2)], count: u64) {
    for _ in 0..count {
        {
            let mut motions = app.world.resource_mut::<CharacterMotionBuffer2D>();
            for &(character, _) in characters {
                motions.move_by(character, Vector2::new(0.05, -0.02));
            }
        }
        frame(app);
    }
}

fn step_cases(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("physics2d/step");
    criterion_parameterized_cases!(
        group,
        [
            ("physics2d.step.resting.500", 500_usize),
            ("physics2d.step.resting.5000", 5_000_usize),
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
    criterion_case!(group, "physics2d.step.static.5000", |b| {
        const COUNT: usize = 5_000;
        let mut app = level(COUNT);
        frames(&mut app, FRAMES);
        let before = fixed_steps(&app);
        b.iter(|| frames(&mut app, FRAMES));
        assert_eq!(fixed_steps(&app) - before, FRAMES);
        with_physics(&app, |world| {
            assert_eq!(world.body_count(), COUNT, "every piece of the level has its body");
            assert_eq!(
                world.collider_count(),
                COUNT,
                "every piece of the level has its collider"
            );
        });
    });
    criterion_parameterized_cases!(
        group,
        [
            ("physics2d.step.contacts.500", 500_usize),
            ("physics2d.step.contacts.5000", 5_000_usize),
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
                .read_events::<CollisionEvent2D>()
                .map_or(0, |events| events.len());
            assert_eq!(touching, count, "every crate stands on one other or the floor");
        },
    );
    criterion_case!(group, "physics2d.step.moving.1000", |b| {
        let (mut app, bodies) = moving_bodies(1_000);
        frames(&mut app, FRAMES);
        let before: Vec<_> = bodies.iter().map(|&body| body_position(&app, body)).collect();
        b.iter(|| frames(&mut app, FRAMES));
        for (&body, before) in bodies.iter().zip(before) {
            let moved = body_position(&app, body) - before;
            assert!(moved.x > 0.1 || moved.y < -0.1, "a body stood still: {moved}");
        }
    });
    criterion_case!(group, "physics2d.step.respawn.1000", |b| {
        const COUNT: usize = 1_000;
        let mut app = game();
        spawn_floor(&mut app, COUNT as f32 * STACK_SPACING, 0.0);
        let old = spawn_wave(&mut app, COUNT);
        frames(&mut app, FRAMES);
        for &entity in &old {
            app.world.despawn(entity);
        }
        let new = spawn_wave(&mut app, COUNT);
        b.iter(|| frame(&mut app));
        with_physics(&app, |world| {
            assert_eq!(world.body_count(), COUNT + 1);
            assert!(old.iter().all(|&entity| !world.has_body(entity)));
            assert!(new.iter().all(|&entity| world.has_body(entity)));
        });
    });
    criterion_case!(group, "physics2d.step.events.1000", |b| {
        const COUNT: usize = 1_000;
        let mut app = crates_in_triggers(COUNT);
        *app.world.resource_mut::<Seen>() = Seen::default();
        b.iter(|| frames(&mut app, FRAMES));
        let seen = app.world.resource::<Seen>();
        assert_eq!(sleeping(&app), 0, "a crate fell asleep in the measured frames");
        assert_eq!(seen.collisions, COUNT as u64 * FRAMES);
        assert_eq!(seen.triggers, COUNT as u64 * FRAMES);
    });
    criterion_case!(group, "physics2d.step.characters.100", |b| {
        let (mut app, characters) = characters(100);
        walk(&mut app, &characters, FRAMES);
        b.iter(|| walk(&mut app, &characters, FRAMES));
        let mut climbed = 0;
        for &(character, start) in &characters {
            let controller = app
                .world
                .get_component::<CharacterController2D>(character)
                .expect("a character keeps its controller");
            assert!(controller.is_grounded(), "a character left the ground");
            let transform = app
                .world
                .get_component::<Transform2D>(character)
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
    let along = |index: usize| index as f32 / QUERIES as f32 * (BODIES / STACK_HEIGHT) as f32 * STACK_SPACING;
    let mut group = c.benchmark_group("physics2d/query");
    criterion_case!(group, "physics2d.query.raycast.1000", |b| {
        let mut app = stacks(BODIES);
        settle(&mut app, BODIES);
        let direction = Vector2::new(0.3, -1.0).normalize();
        let mut hits = 0;
        with_physics(&app, |world| {
            b.iter(|| {
                hits = (0..QUERIES)
                    .filter_map(|index| {
                        let origin = Vector2::new(along(index), 20.0);
                        black_box(world.raycast(origin, direction, 100.0, PhysicsQueryFilter2D::default()))
                    })
                    .count();
            });
        });
        assert_eq!(hits, QUERIES, "every ray ends on a crate or the floor");
    });
    criterion_case!(group, "physics2d.query.overlap.1000", |b| {
        let mut app = stacks(BODIES);
        settle(&mut app, BODIES);
        let mut reached = 0;
        with_physics(&app, |world| {
            b.iter(|| {
                reached = (0..QUERIES)
                    .filter(|&index| {
                        let center = Vector2::new(along(index), (index % STACK_HEIGHT) as f32 + 0.5);
                        let found = world.overlap_circle(center, 1.5, PhysicsQueryFilter2D::default());
                        !black_box(found).is_empty()
                    })
                    .count();
            });
        });
        assert_eq!(reached, QUERIES, "every circle reaches a stack");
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
