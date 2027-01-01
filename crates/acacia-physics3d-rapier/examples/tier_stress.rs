//! Tier-sized frames on the engine's headless physics stack, timed by the
//! scheduler's profiler. Each tier spawns a physics scene and a game's worth
//! of systems, then reports where the frame's work goes: to world-exclusive
//! or declared systems, in the engine or in the game, and how many tables the
//! world holds.

use std::collections::HashMap;
use std::hint::black_box;
use std::time::Duration;

use acacia_app::{App, DefaultPlugins, Time};
use acacia_benchmark_support::{record_measurement, set_case};
use acacia_core::{BodyType, Quaternion, Vector3};
use acacia_ecs::{
    Active, Component, Entity, Phase, Query, Transform3D, World, WorldTransform3D, enable_profiling, take_frame_timings,
};
use acacia_node::NodePlugin;
use acacia_physics3d::{Collider3D, ColliderShape3D, Rigidbody3D};
use acacia_physics3d_rapier::PhysicsPlugin3D;

/// One 60 Hz frame, so every frame runs exactly one fixed physics step.
const FRAME: Duration = Duration::from_nanos(16_666_667);
const WARMUP_FRAMES: usize = 5;
const LANES: usize = 16;
/// Every eighth game system takes the whole world.
const EXCLUSIVE_EVERY: usize = 8;
/// One body in five is dynamic; the rest are static scenery.
const DYNAMIC_EVERY: usize = 5;

struct Tier {
    case: &'static str,
    bodies: usize,
    game_systems: usize,
    kinds: usize,
    frames: usize,
}

/// Assumed tier sizes: bodies in the scene, systems the game adds, and how
/// many marker kinds split the bodies into further tables.
const TIERS: [Tier; 3] = [
    Tier {
        case: "stress.indie",
        bodies: 2_000,
        game_systems: 64,
        kinds: 1,
        frames: 60,
    },
    Tier {
        case: "stress.aa",
        bodies: 20_000,
        game_systems: 256,
        kinds: 4,
        frames: 30,
    },
    Tier {
        case: "stress.aaa",
        bodies: 80_000,
        game_systems: 1_024,
        kinds: 16,
        frames: 15,
    },
];

/// Per-body game state; systems writing one lane conflict, lanes do not.
trait Lane: Component {
    fn value(&mut self) -> &mut f32;
}

macro_rules! lanes {
    ($($lane:ident = $index:literal),+ $(,)?) => {
        $(
            struct $lane(f32);

            impl Component for $lane {
                const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::never();

                fn name() -> &'static str {
                    stringify!($lane)
                }
            }

            impl Lane for $lane {
                fn value(&mut self) -> &mut f32 {
                    &mut self.0
                }
            }
        )+

        fn register_lanes(world: &mut World) {
            $(world.register_component::<$lane>(stringify!($lane));)+
        }

        fn insert_lane(world: &mut World, entity: Entity, lane: usize) {
            match lane {
                $($index => world.insert(entity, $lane(0.0)),)+
                _ => unreachable!("lane {lane} is out of range"),
            }
        }

        fn add_lane_system(app: &mut App, lane: usize) {
            match lane {
                $($index => app.add_system(Phase::Update, game_lane::<$lane>),)+
                _ => unreachable!("lane {lane} is out of range"),
            };
        }
    };
}

lanes!(
    Lane0 = 0,
    Lane1 = 1,
    Lane2 = 2,
    Lane3 = 3,
    Lane4 = 4,
    Lane5 = 5,
    Lane6 = 6,
    Lane7 = 7,
    Lane8 = 8,
    Lane9 = 9,
    Lane10 = 10,
    Lane11 = 11,
    Lane12 = 12,
    Lane13 = 13,
    Lane14 = 14,
    Lane15 = 15,
);

macro_rules! kinds {
    ($($kind:ident = $index:literal),+ $(,)?) => {
        $(
            /// A marker that only splits bodies into another table.
            struct $kind;

            impl Component for $kind {
                const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::never();

                fn name() -> &'static str {
                    stringify!($kind)
                }
            }
        )+

        fn register_kinds(world: &mut World) {
            $(world.register_component::<$kind>(stringify!($kind));)+
        }

        fn insert_kind(world: &mut World, entity: Entity, kind: usize) {
            match kind {
                $($index => world.insert(entity, $kind),)+
                _ => unreachable!("kind {kind} is out of range"),
            }
        }
    };
}

kinds!(
    Kind0 = 0,
    Kind1 = 1,
    Kind2 = 2,
    Kind3 = 3,
    Kind4 = 4,
    Kind5 = 5,
    Kind6 = 6,
    Kind7 = 7,
    Kind8 = 8,
    Kind9 = 9,
    Kind10 = 10,
    Kind11 = 11,
    Kind12 = 12,
    Kind13 = 13,
    Kind14 = 14,
    Kind15 = 15,
);

fn game_lane<L: Lane>(mut rows: Query<(&WorldTransform3D, &mut L), Active>) {
    for (transform, mut lane) in rows.iter_mut() {
        let value = lane.value();
        *value = *value * 0.99 + transform.position().y * 0.01;
    }
}

fn game_exclusive(world: &mut World) {
    black_box(world.alive_count());
}

/// Bodies on a grid three units apart, dynamic ones in a column field of
/// their own, so nothing touches and the step cost is the bodies' own.
fn body_position(index: usize) -> Vector3 {
    const SIDE: usize = 64;
    let x = (index % SIDE) as f32 * 3.0;
    let y = ((index / SIDE) % SIDE) as f32 * 3.0;
    let z = (index / (SIDE * SIDE)) as f32 * 3.0;
    let offset = if index.is_multiple_of(DYNAMIC_EVERY) {
        10_000.0
    } else {
        0.0
    };
    Vector3::new(x + offset, y, z)
}

fn build(tier: &Tier) -> App {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_plugin(NodePlugin);
    app.add_plugin(PhysicsPlugin3D);
    register_lanes(&mut app.world);
    register_kinds(&mut app.world);

    for index in 0..tier.bodies {
        let entity = app.world.spawn();
        let body_type = if index.is_multiple_of(DYNAMIC_EVERY) {
            BodyType::Dynamic
        } else {
            BodyType::Static
        };
        let position = body_position(index);
        app.world
            .insert(entity, Rigidbody3D::default().with_body_type(body_type));
        app.world.insert(
            entity,
            Collider3D::default().with_shape(ColliderShape3D::Sphere { radius: 0.5 }),
        );
        app.world.insert(
            entity,
            Transform3D::identity()
                .with_local_position(position)
                .with_local_rotation(Quaternion::IDENTITY)
                .with_local_scale(Vector3::ONE),
        );
        app.world.insert(
            entity,
            acacia_ecs::Transform3D::identity()
                .with_local_position(position)
                .with_local_rotation(Quaternion::IDENTITY)
                .with_local_scale(Vector3::ONE)
                .to_world(),
        );
        insert_lane(&mut app.world, entity, index % LANES);
        insert_kind(&mut app.world, entity, (index / LANES) % tier.kinds);
    }

    for system in 0..tier.game_systems {
        if system % EXCLUSIVE_EVERY == EXCLUSIVE_EVERY - 1 {
            app.add_exclusive_system(Phase::Update, game_exclusive);
        } else {
            add_lane_system(&mut app, system % LANES);
        }
    }
    app
}

fn frame(app: &mut App) {
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_before_schedule(FRAME);
    app.update();
}

/// Frame work in microseconds, split by owner and by whether the system
/// held the whole world.
#[derive(Clone, Copy, Default)]
struct Work {
    engine_exclusive: f64,
    engine_declared: f64,
    game_exclusive: f64,
    game_declared: f64,
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

fn measure(tier: &Tier) {
    let mut app = build(tier);
    for _ in 0..WARMUP_FRAMES {
        frame(&mut app);
    }
    let tables = app.world.archetypes().active_ids().len();

    enable_profiling(true);
    let mut totals = Vec::with_capacity(tier.frames);
    let mut work = Vec::with_capacity(tier.frames);
    let mut per_system: HashMap<String, (bool, f64)> = HashMap::new();
    let mut systems = 0;
    for _ in 0..tier.frames {
        frame(&mut app);
        let timings = take_frame_timings().expect("a profiled frame records its timings");
        let mut frame_work = Work::default();
        systems = timings.system_timings.len();
        for system in &timings.system_timings {
            let slot = match (system.name.contains("game_"), system.exclusive) {
                (false, true) => &mut frame_work.engine_exclusive,
                (false, false) => &mut frame_work.engine_declared,
                (true, true) => &mut frame_work.game_exclusive,
                (true, false) => &mut frame_work.game_declared,
            };
            *slot += system.duration_us;
            let entry = per_system.entry(system.name.clone()).or_insert((system.exclusive, 0.0));
            entry.1 += system.duration_us;
        }
        totals.push(timings.total_us);
        work.push(frame_work);
    }
    enable_profiling(false);

    let frame_us = median(&mut totals);
    let column = |pick: fn(&Work) -> f64| median(&mut work.iter().map(pick).collect::<Vec<_>>());
    let split = Work {
        engine_exclusive: column(|work| work.engine_exclusive),
        engine_declared: column(|work| work.engine_declared),
        game_exclusive: column(|work| work.game_exclusive),
        game_declared: column(|work| work.game_declared),
    };

    set_case(tier.case);
    record_measurement("nanoseconds", frame_us * 1_000.0);
    for (suffix, value) in [
        ("engine-exclusive", split.engine_exclusive),
        ("engine-declared", split.engine_declared),
        ("game-exclusive", split.game_exclusive),
        ("game-declared", split.game_declared),
    ] {
        set_case(&format!("{}.{suffix}", tier.case));
        record_measurement("nanoseconds", value * 1_000.0);
    }
    set_case(&format!("{}.tables", tier.case));
    record_measurement("count", tables as f64);

    println!(
        "{}: {} bodies, {systems} systems timed, {tables} tables, frame {:.2} ms",
        tier.case,
        tier.bodies,
        frame_us / 1_000.0
    );
    println!(
        "  work per frame (ms): engine exclusive {:.2}, engine declared {:.2}, \
         game exclusive {:.2}, game declared {:.2}",
        split.engine_exclusive / 1_000.0,
        split.engine_declared / 1_000.0,
        split.game_exclusive / 1_000.0,
        split.game_declared / 1_000.0
    );
    let mut heaviest: Vec<_> = per_system.into_iter().collect();
    heaviest.sort_by(|left, right| right.1.1.total_cmp(&left.1.1));
    for (name, (exclusive, total)) in heaviest.into_iter().take(6) {
        let kind = if exclusive { "exclusive" } else { "declared" };
        println!(
            "  {:>9.3} ms/frame  {kind:<9}  {name}",
            total / tier.frames as f64 / 1_000.0
        );
    }
}

fn main() {
    for tier in &TIERS {
        measure(tier);
    }
}
