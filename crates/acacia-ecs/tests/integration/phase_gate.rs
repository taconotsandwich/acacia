use core::sync::atomic::{AtomicU32, Ordering};

use acacia_ecs::command::{CommandQueue, Commands};
use acacia_ecs::component::{Health, Position, Velocity};
use acacia_ecs::query::state::QueryState;
use acacia_ecs::resource::Resource;
use acacia_ecs::schedule::{FrameExecution, Phase, Schedule};
use acacia_ecs::system::param::{Query, ResMut};
use acacia_ecs::world::World;
use acacia_ecs::world_access::WorldAccess;
use acacia_ecs::Active;

// ---------------------------------------------------------------------------
// Test 6: query_state_archetype_list_snapshot
// ---------------------------------------------------------------------------

#[test]
fn query_state_archetype_list_snapshot() {
    let _test_context = crate::test_context();
    let mut world = World::new();

    let e1 = world.spawn();
    world.insert(
        e1,
        Position {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
    );

    let e2 = world.spawn();
    world.insert(
        e2,
        Position {
            x: 2.0,
            y: 0.0,
            z: 0.0,
        },
    );
    world.insert(
        e2,
        Velocity {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
    );

    let e3 = world.spawn();
    world.insert(e3, Health { hp: 100 });

    let state_pos = QueryState::<&Position, Active>::new(&world);
    let state_vel = QueryState::<&Velocity, Active>::new(&world);

    let matched_pos_count = state_pos.matched_archetypes().len();
    let matched_vel_count = state_vel.matched_archetypes().len();

    insta::assert_json_snapshot!("query_state_pos_archetype_count", matched_pos_count);
    insta::assert_json_snapshot!("query_state_vel_archetype_count", matched_vel_count);
}

// ---------------------------------------------------------------------------
// Test 7: phase_executor_ordering_snapshot
// ---------------------------------------------------------------------------

struct Log {
    entries: Vec<String>,
}

impl Resource for Log {}

#[test]
fn frame_execution_selects_update_and_render_phases_independently() {
    let _test_context = crate::test_context();
    fn early(mut log: ResMut<Log>) {
        log.entries.push("early".to_string());
    }
    fn update(mut log: ResMut<Log>) {
        log.entries.push("update".to_string());
    }
    fn pre_render(mut log: ResMut<Log>) {
        log.entries.push("pre_render".to_string());
    }
    fn render(mut log: ResMut<Log>) {
        log.entries.push("render".to_string());
    }
    fn post_render(mut log: ResMut<Log>) {
        log.entries.push("post_render".to_string());
    }

    let mut world = World::new();
    world.insert_resource(Log {
        entries: Vec::new(),
    });
    let mut schedule = Schedule::new();
    schedule.add_system(Phase::EarlyUpdate, early);
    schedule.add_system(Phase::Update, update);
    schedule.add_system(Phase::PreRender, pre_render);
    schedule.add_system(Phase::Render, render);
    schedule.add_system(Phase::PostRender, post_render);

    schedule.run_frame(&mut world, FrameExecution::UpdateOnly);
    assert_eq!(world.resource::<Log>().entries, ["early", "update"]);

    world.resource_mut::<Log>().entries.clear();
    schedule.run_frame(&mut world, FrameExecution::RenderOnly);
    assert_eq!(
        world.resource::<Log>().entries,
        ["pre_render", "render", "post_render"]
    );

    world.resource_mut::<Log>().entries.clear();
    schedule.run_once(&mut world);
    assert_eq!(
        world.resource::<Log>().entries,
        ["early", "update", "pre_render", "render", "post_render"]
    );
}

#[test]
fn phase_executor_ordering_snapshot() {
    let _test_context = crate::test_context();
    fn sys_first(mut log: ResMut<Log>) {
        log.entries.push("first".to_string());
    }
    fn sys_second(mut log: ResMut<Log>) {
        log.entries.push("second".to_string());
    }
    fn sys_third(mut log: ResMut<Log>) {
        log.entries.push("third".to_string());
    }

    let mut world = World::new();
    world.insert_resource(Log {
        entries: Vec::new(),
    });

    let mut schedule = Schedule::new();
    schedule.add_system_to_set(Phase::Update, "Third", sys_third);
    schedule.add_system_to_set(Phase::Update, "First", sys_first);
    schedule.add_system_to_set(Phase::Update, "Second", sys_second);
    schedule.configure_set_order(Phase::Update, "First", "Second");
    schedule.configure_set_order(Phase::Update, "Second", "Third");
    schedule.run_once(&mut world);

    let log = world.resource::<Log>();
    insta::assert_json_snapshot!("phase_executor_ordering", &log.entries);
}

// ---------------------------------------------------------------------------
// Test 8: system_set_ordering_cycle (should panic with "cycle")
// ---------------------------------------------------------------------------

#[test]
#[should_panic(expected = "cycle")]
fn system_set_ordering_cycle() {
    let _test_context = crate::test_context();
    fn sys_a() {}
    fn sys_b() {}

    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add_system_to_set(Phase::Update, "A", sys_a);
    schedule.add_system_to_set(Phase::Update, "B", sys_b);
    schedule.configure_set_order(Phase::Update, "A", "B");
    schedule.configure_set_order(Phase::Update, "B", "A");
    schedule.run_once(&mut world);
}

// ---------------------------------------------------------------------------
// Test 9: thousand_entity_velocity_update
// ---------------------------------------------------------------------------

#[test]
fn thousand_entity_velocity_update() {
    let _test_context = crate::test_context();
    use acacia_ecs::system::param::Query;

    fn velocity_system(mut query: Query<(&mut Position, &Velocity), Active>) {
        for (pos, vel) in query.iter_mut() {
            pos.x += vel.x;
            pos.y += vel.y;
            pos.z += vel.z;
        }
    }

    let mut world = World::new();
    let entity_count = 1000usize;

    for i in 0..entity_count {
        let e = world.spawn();
        world.insert(
            e,
            Position {
                x: i as f32,
                y: 0.0,
                z: 0.0,
            },
        );
        world.insert(
            e,
            Velocity {
                x: 1.0,
                y: 0.5,
                z: 0.0,
            },
        );
    }

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::Update, velocity_system);

    let frames = 60;
    for _ in 0..frames {
        schedule.run_once(&mut world);
    }

    let mut count = 0usize;
    world.query_each::<(&Position, &Velocity), Active, ()>(|(pos, vel)| {
        assert!((vel.x - 1.0f32).abs() < f32::EPSILON);
        assert!((vel.y - 0.5f32).abs() < f32::EPSILON);
        assert!(
            pos.x >= frames as f32,
            "position x should have grown by at least {} frames",
            frames
        );
        count += 1;
    });
    assert_eq!(count, entity_count, "all entities should be found by query");
}

// ---------------------------------------------------------------------------
// Test 10: spawn_invisible_until_flush
// ---------------------------------------------------------------------------

#[test]
fn spawn_invisible_until_flush() {
    let _test_context = crate::test_context();
    let mut world = World::new();
    let mut queue = CommandQueue::new();

    let entity = {
        let cell = WorldAccess::from_world(&mut world);
        let mut cmds = Commands::new(&mut queue, cell);
        let e = cmds.spawn_empty();
        cmds.insert(
            e,
            Position {
                x: 7.0,
                y: 0.0,
                z: 0.0,
            },
        );
        e
    };

    let mut count_before = 0usize;
    world.query_each::<&Position, Active, ()>(|_pos| {
        count_before += 1;
    });
    assert_eq!(
        count_before, 0,
        "entity should not appear in query before flush"
    );

    queue.apply(&mut world);

    let mut count_after = 0usize;
    world.query_each::<&Position, Active, ()>(|_pos| {
        count_after += 1;
    });
    assert_eq!(count_after, 1, "entity should appear in query after flush");
    assert!(world.is_alive(entity));
}

// ---------------------------------------------------------------------------
// Parallel execution tests
// ---------------------------------------------------------------------------

struct CountA(u32);
impl Resource for CountA {}

struct CountB(u32);
impl Resource for CountB {}

#[test]
fn parallel_independent_systems_produce_correct_results() {
    let _test_context = crate::test_context();
    fn inc_a(mut a: ResMut<CountA>) {
        a.0 += 1;
    }
    fn inc_b(mut b: ResMut<CountB>) {
        b.0 += 10;
    }

    let mut world = World::new();
    world.insert_resource(CountA(0));
    world.insert_resource(CountB(0));

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::Update, inc_a);
    schedule.add_system(Phase::Update, inc_b);

    for _ in 0..100 {
        schedule.run_once(&mut world);
    }

    assert_eq!(world.resource::<CountA>().0, 100);
    assert_eq!(world.resource::<CountB>().0, 1000);
}

#[test]
fn parallel_conflicting_systems_deterministic() {
    let _test_context = crate::test_context();
    fn add_one(mut a: ResMut<CountA>) {
        a.0 += 1;
    }
    fn add_ten(mut a: ResMut<CountA>) {
        a.0 += 10;
    }

    let mut world = World::new();
    world.insert_resource(CountA(0));

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::Update, add_one);
    schedule.add_system(Phase::Update, add_ten);

    for _ in 0..100 {
        schedule.run_once(&mut world);
    }

    assert_eq!(world.resource::<CountA>().0, 1100);
}

#[test]
fn parallel_commands_flush_correctly() {
    let _test_context = crate::test_context();
    fn spawn_entity(mut cmds: Commands) {
        cmds.spawn_empty();
    }

    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add_system(Phase::Update, spawn_entity);

    for _ in 0..10 {
        schedule.run_once(&mut world);
    }

    assert_eq!(world.alive_count(), 10);
}

#[test]
fn par_each_read_visits_all_entities() {
    let _test_context = crate::test_context();
    fn count_positions(query: Query<&Position, Active>) {
        let count = AtomicU32::new(0);
        query.par_each(|_pos| {
            count.fetch_add(1, Ordering::Relaxed);
        });
        let total = count.load(Ordering::Relaxed);
        assert_eq!(total, 500);
    }

    let mut world = World::new();
    for i in 0..500 {
        let e = world.spawn();
        world.insert(
            e,
            Position {
                x: i as f32,
                y: 0.0,
                z: 0.0,
            },
        );
    }

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::Update, count_positions);
    schedule.run_once(&mut world);
}

#[test]
fn par_each_mut_modifies_all_entities() {
    let _test_context = crate::test_context();
    fn double_health(mut query: Query<&mut Health, Active>) {
        query.par_each_mut(|h| {
            h.hp *= 2;
        });
    }

    let mut world = World::new();
    for _ in 0..200 {
        let e = world.spawn();
        world.insert(e, Health { hp: 10 });
    }

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::Update, double_health);
    schedule.run_once(&mut world);

    let mut count = 0u32;
    world.query_each::<&Health, Active, ()>(|h| {
        assert_eq!(h.hp, 20);
        count += 1;
    });
    assert_eq!(count, 200);
}

#[test]
fn par_each_empty_query() {
    let _test_context = crate::test_context();
    fn count_entities(query: Query<&Health, Active>) {
        let count = AtomicU32::new(0);
        query.par_each(|_| {
            count.fetch_add(1, Ordering::Relaxed);
        });
        assert_eq!(count.load(Ordering::Relaxed), 0);
    }

    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add_system(Phase::Update, count_entities);
    schedule.run_once(&mut world);
}

#[test]
fn par_each_single_entity() {
    let _test_context = crate::test_context();
    fn check_single(query: Query<&Position, Active>) {
        let count = AtomicU32::new(0);
        query.par_each(|pos| {
            assert!((pos.x - 42.0).abs() < f32::EPSILON);
            count.fetch_add(1, Ordering::Relaxed);
        });
        assert_eq!(count.load(Ordering::Relaxed), 1);
    }

    let mut world = World::new();
    let e = world.spawn();
    world.insert(
        e,
        Position {
            x: 42.0,
            y: 0.0,
            z: 0.0,
        },
    );

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::Update, check_single);
    schedule.run_once(&mut world);
}
