use core::any::TypeId;

use acacia_benchmark_support::allocations_during;
use acacia_core::ComponentTypeId;

use super::*;
use crate::command::Commands;
use crate::component::{Position, Velocity};
use crate::query::policy::Active;
use crate::schedule::{IntoSystemConfig, PhaseExecutor, SystemConfig, SystemSet};
use crate::system::param::{Query, ResMut};

/// How often the system under test ran.
#[derive(Default)]
struct Runs(u32);
impl Resource for Runs {}

struct Gate(bool);
impl Resource for Gate {}

struct Score(u32);
impl Resource for Score {}

const AT_ORIGIN: Position = Position { x: 0.0, y: 0.0, z: 0.0 };
const AT_REST: Velocity = Velocity { x: 0.0, y: 0.0, z: 0.0 };

/// A world that knows the components these tests use.
fn registered() -> World {
    let mut world = World::new();
    world.register_component::<Position>("Position");
    world.register_component::<Velocity>("Velocity");
    world
}

fn count(mut runs: ResMut<'_, Runs>) {
    runs.0 += 1;
}

fn gate_is_open(gate: Res<'_, Gate>) -> bool {
    gate.0
}

fn bystander() {}

/// One phase with the system under test between two that touch nothing, so
/// that the parallel executor does not take the phase for a serial one.
struct Frames {
    world: World,
    executor: PhaseExecutor,
}

impl Frames {
    fn new(world: World, config: SystemConfig, parallel: bool) -> Self {
        let mut frames = Self {
            world,
            executor: PhaseExecutor::new(),
        };
        frames.world.insert_resource(Runs::default());
        frames.executor.set_parallel(parallel);
        frames.executor.add_system(bystander.into_config().into_boxed_system());
        frames
            .executor
            .add_system_to_set(config.set_label, config.into_boxed_system());
        frames.executor.add_system(bystander.into_config().into_boxed_system());
        frames.executor.initialize(&mut frames.world);
        frames
    }

    /// Run one frame and say whether the system ran in it.
    fn runs(&mut self) -> bool {
        let before = self.world.resource::<Runs>().0;
        self.executor.run(&mut self.world);
        let runs = self.world.resource::<Runs>().0 - before;
        assert!(runs <= 1, "one frame runs a system once");
        runs == 1
    }
}

/// `check` on frames of `config` under each executor.
fn on_both_executors(world: fn() -> World, config: fn() -> SystemConfig, check: fn(Frames)) {
    for parallel in [false, true] {
        check(Frames::new(world(), config(), parallel));
    }
}

#[test]
fn a_system_runs_only_in_frames_where_its_condition_holds() {
    fn world() -> World {
        let mut world = registered();
        world.insert_resource(Gate(false));
        world
    }
    on_both_executors(
        world,
        || count.run_if(gate_is_open),
        |mut frames| {
            assert!(!frames.runs());
            frames.world.resource_mut::<Gate>().0 = true;
            assert!(frames.runs());
            assert!(frames.runs());
            frames.world.resource_mut::<Gate>().0 = false;
            assert!(!frames.runs());
        },
    );
}

#[test]
fn a_change_waits_while_another_condition_holds_the_system_back() {
    fn world() -> World {
        let mut world = registered();
        world.insert_resource(Score(0));
        world.insert_resource(Gate(true));
        world
    }
    let orders: [fn() -> SystemConfig; 2] = [
        || count.run_if(resource_changed::<Score>()).run_if(gate_is_open),
        || count.run_if(gate_is_open).run_if(resource_changed::<Score>()),
    ];
    for config in orders {
        on_both_executors(world, config, |mut frames| {
            assert!(frames.runs());
            assert!(!frames.runs(), "the gate alone is not enough");

            frames.world.resource_mut::<Gate>().0 = false;
            frames.world.resource_mut::<Score>().0 = 1;
            assert!(!frames.runs());
            assert!(!frames.runs());

            frames.world.resource_mut::<Gate>().0 = true;
            assert!(frames.runs(), "the change is still unseen");
            assert!(!frames.runs());
        });
    }
}

#[test]
fn a_change_told_by_either_of_two_conditions_is_enough() {
    fn world() -> World {
        let mut world = registered();
        world.insert_resource(Score(0));
        let entity = world.spawn();
        world.add_component(entity, AT_ORIGIN);
        world
    }
    let orders: [fn() -> SystemConfig; 2] = [
        || count.run_if(resource_changed::<Score>().or(component_changed::<Position>())),
        || count.run_if(component_changed::<Position>().or(resource_changed::<Score>())),
    ];
    for config in orders {
        on_both_executors(world, config, |mut frames| {
            assert!(frames.runs());
            assert!(!frames.runs());

            frames.world.resource_mut::<Score>().0 = 1;
            assert!(frames.runs());
            assert!(!frames.runs());

            let entity = frames.world.spawn();
            frames.world.add_component(entity, AT_ORIGIN);
            assert!(frames.runs());
            assert!(!frames.runs());

            frames.world.resource_mut::<Score>().0 = 2;
            frames.world.get_component_mut::<Position>(entity).unwrap().x = 1.0;
            assert!(frames.runs());
            assert!(!frames.runs(), "one run answers both");
        });
    }
}

#[test]
fn a_skipped_system_sees_every_change_since_its_last_run() {
    struct Seen(Vec<f32>);
    impl Resource for Seen {}

    fn look(
        moved: Query<'_, &Position, Active, Changed<Position>>,
        new: Query<'_, &Position, Active, Added<Position>>,
        score: Res<'_, Score>,
        mut seen: ResMut<'_, Seen>,
        mut runs: ResMut<'_, Runs>,
    ) {
        seen.0 = moved.iter().chain(new.iter()).map(|position| position.x).collect();
        seen.0.push(if score.is_changed() { 1.0 } else { 0.0 });
        runs.0 += 1;
    }
    fn world() -> World {
        let mut world = registered();
        world.insert_resource(Gate(true));
        world.insert_resource(Score(0));
        world.insert_resource(Seen(Vec::new()));
        world
    }
    on_both_executors(
        world,
        || look.run_if(gate_is_open),
        |mut frames| {
            let first = frames.world.spawn();
            frames.world.add_component(first, AT_ORIGIN);
            assert!(frames.runs());
            assert!(frames.runs());
            assert_eq!(frames.world.resource::<Seen>().0, [0.0]);

            frames.world.resource_mut::<Gate>().0 = false;
            frames.world.get_component_mut::<Position>(first).unwrap().x = 1.0;
            assert!(!frames.runs());
            let second = frames.world.spawn();
            frames.world.add_component(second, Position { x: 2.0, ..AT_ORIGIN });
            frames.world.resource_mut::<Score>().0 = 1;
            assert!(!frames.runs());

            frames.world.resource_mut::<Gate>().0 = true;
            assert!(frames.runs());
            assert_eq!(frames.world.resource::<Seen>().0, [1.0, 2.0, 1.0]);
        },
    );
}

#[test]
fn what_a_system_writes_does_not_make_it_run_again() {
    fn write(mut score: ResMut<'_, Score>, mut moving: Query<'_, &mut Position, Active>, mut runs: ResMut<'_, Runs>) {
        score.0 += 1;
        moving.each_mut(|mut position| position.x += 1.0);
        runs.0 += 1;
    }
    fn world() -> World {
        let mut world = registered();
        world.insert_resource(Score(0));
        let entity = world.spawn();
        world.add_component(entity, AT_ORIGIN);
        world
    }
    let watched: [fn() -> SystemConfig; 2] = [
        || write.run_if(resource_changed::<Score>()),
        || write.run_if(component_changed::<Position>()),
    ];
    for config in watched {
        on_both_executors(world, config, |mut frames| {
            assert!(frames.runs());
            assert!(!frames.runs());
        });
    }
}

#[test]
fn a_resource_is_changed_by_an_insertion_or_a_write() {
    on_both_executors(
        registered,
        || count.run_if(resource_changed::<Score>()),
        |mut frames| {
            assert!(!frames.runs(), "there is no score yet");
            frames.world.insert_resource(Score(1));
            assert!(frames.runs());
            assert!(!frames.runs());

            assert_eq!(frames.world.resource_mut::<Score>().0, 1);
            assert!(!frames.runs(), "looking is not writing");
            frames.world.resource_mut::<Score>().0 = 2;
            assert!(frames.runs());

            let score = frames.world.remove_resource::<Score>().unwrap();
            assert!(!frames.runs());
            frames.world.insert_resource(score);
            assert!(frames.runs());
            assert!(!frames.runs());
        },
    );
}

#[test]
fn a_resource_exists_from_its_insertion_to_its_removal() {
    on_both_executors(
        registered,
        || count.run_if(resource_exists::<Score>()),
        |mut frames| {
            assert!(!frames.runs());
            frames.world.insert_resource(Score(1));
            assert!(frames.runs());
            assert!(frames.runs());
            frames.world.remove_resource::<Score>();
            assert!(!frames.runs());
        },
    );
}

#[test]
fn a_component_is_changed_by_a_new_row_or_a_write() {
    fn world() -> World {
        let mut world = registered();
        let entity = world.spawn();
        world.add_component(entity, AT_ORIGIN);
        world
    }
    on_both_executors(
        world,
        || count.run_if(component_changed::<Position>()),
        |mut frames| {
            assert!(frames.runs(), "a row from before the first run is unseen");
            assert!(!frames.runs());

            let entity = frames.world.spawn();
            assert!(!frames.runs(), "an entity without the component");
            frames.world.add_component(entity, AT_REST);
            assert!(!frames.runs(), "another component");
            frames.world.add_component(entity, AT_ORIGIN);
            assert!(frames.runs(), "a row in a table made after the first run");
            assert!(!frames.runs());

            assert_eq!(frames.world.get_component_mut::<Position>(entity).unwrap().x, 0.0);
            assert!(!frames.runs(), "looking is not writing");
            frames.world.get_component_mut::<Position>(entity).unwrap().x = 1.0;
            assert!(frames.runs());

            frames.world.get_component_mut::<Velocity>(entity).unwrap().x = 1.0;
            assert!(!frames.runs(), "a write to its neighbour");
            frames.world.remove_component::<Velocity>(entity);
            assert!(!frames.runs(), "a move to another table");
            frames.world.despawn(entity);
            assert!(!frames.runs(), "a row that went");
        },
    );
}

#[test]
fn a_component_is_changed_when_it_becomes_active() {
    fn world() -> World {
        let mut world = registered();
        let entity = world.spawn();
        world.add_component(entity, AT_ORIGIN);
        world.insert_resource(Subject(entity));
        world
    }
    struct Subject(acacia_core::Entity);
    impl Resource for Subject {}

    on_both_executors(
        world,
        || count.run_if(component_changed::<Position>()),
        |mut frames| {
            let entity = frames.world.resource::<Subject>().0;
            assert!(frames.runs());

            frames.world.set_active(entity, false);
            assert!(!frames.runs());
            frames.world.get_component_mut::<Position>(entity).unwrap().x = 1.0;
            assert!(frames.runs(), "a write to an inactive row");
            frames.world.set_active(entity, true);
            assert!(frames.runs());
            assert!(!frames.runs());

            frames.world.set_component_enabled::<Position>(entity, false);
            assert!(!frames.runs());
            frames.world.set_component_enabled::<Position>(entity, true);
            assert!(frames.runs());
            assert!(!frames.runs());
        },
    );
}

#[test]
fn a_table_whose_rows_are_all_gone_has_no_change() {
    on_both_executors(
        registered,
        || count.run_if(component_changed::<Position>()),
        |mut frames| {
            let entity = frames.world.spawn();
            frames.world.add_component(entity, AT_ORIGIN);
            frames.world.despawn(entity);
            assert!(!frames.runs());
        },
    );
}

#[test]
fn a_conditional_system_applies_its_commands() {
    fn spawn(mut commands: Commands<'_>, mut runs: ResMut<'_, Runs>) {
        let entity = commands.spawn_empty();
        commands.insert(entity, AT_ORIGIN);
        runs.0 += 1;
    }
    fn world() -> World {
        let mut world = registered();
        world.insert_resource(Gate(true));
        world
    }
    fn positions(world: &World) -> usize {
        let mut positions = 0;
        world.query_each::<&Position, Active, ()>(|_| positions += 1);
        positions
    }
    on_both_executors(
        world,
        || spawn.run_if(gate_is_open),
        |mut frames| {
            assert!(frames.runs());
            assert_eq!(positions(&frames.world), 1);
            frames.world.resource_mut::<Gate>().0 = false;
            assert!(!frames.runs());
            assert_eq!(positions(&frames.world), 1);
        },
    );
}

#[test]
fn what_a_system_does_through_commands_makes_it_run_again() {
    fn spawn(mut commands: Commands<'_>, mut runs: ResMut<'_, Runs>) {
        let entity = commands.spawn_empty();
        commands.insert(entity, AT_ORIGIN);
        runs.0 += 1;
    }
    fn world() -> World {
        let mut world = registered();
        let entity = world.spawn();
        world.add_component(entity, AT_ORIGIN);
        world
    }
    on_both_executors(
        world,
        || spawn.run_if(component_changed::<Position>()),
        |mut frames| {
            assert!(frames.runs());
            assert!(frames.runs());
        },
    );
}

#[test]
fn a_conditional_system_declares_what_its_conditions_read() {
    let mut world = registered();
    let mut system = count
        .run_if(gate_is_open)
        .run_if(component_changed::<Position>())
        .into_boxed_system();
    system.initialize(&mut world);

    let access = system.access();
    assert!(access.resource_reads().contains(&TypeId::of::<Gate>()));
    assert!(access.component_reads().contains(&ComponentTypeId::of::<Position>()));
    assert!(access.resource_writes().contains(&TypeId::of::<Runs>()));
    assert!(access.component_writes().is_empty());

    let mut system = count
        .run_if(gate_is_open.or(component_changed::<Position>()))
        .into_boxed_system();
    system.initialize(&mut world);
    assert!(system.access().resource_reads().contains(&TypeId::of::<Gate>()));
    assert!(
        system
            .access()
            .component_reads()
            .contains(&ComponentTypeId::of::<Position>())
    );
}

#[test]
fn a_conditional_system_keeps_its_name() {
    assert_eq!(
        count.run_if(gate_is_open).into_boxed_system().name(),
        count.into_config().into_boxed_system().name(),
    );
}

#[test]
fn a_set_and_a_condition_go_on_in_either_order() {
    struct Late;
    impl SystemSet for Late {
        fn label() -> &'static str {
            "Late"
        }
    }

    let configs = [
        count.in_set::<Late>().run_if(gate_is_open),
        count.run_if(gate_is_open).in_set::<Late>(),
    ];
    for config in configs {
        assert_eq!(config.set_label, "Late");
        let mut world = registered();
        world.insert_resource(Gate(false));
        assert!(!Frames::new(world, config, false).runs());
    }
    assert_eq!(count.run_if(gate_is_open).set_label, "");
}

#[test]
#[should_panic(expected = "a run condition of system")]
fn a_condition_that_writes_is_refused() {
    fn close(mut gate: ResMut<'_, Gate>) -> bool {
        core::mem::replace(&mut gate.0, false)
    }
    count
        .run_if(gate_is_open.or(close))
        .into_boxed_system()
        .initialize(&mut World::new());
}

#[test]
fn asking_the_supplied_conditions_allocates_nothing() {
    let mut world = registered();
    world.insert_resource(Runs::default());
    world.insert_resource(Score(0));
    let entity = world.spawn();
    world.add_component(entity, AT_ORIGIN);
    let mut system = count
        .run_if(resource_exists::<Score>())
        .run_if(resource_changed::<Score>())
        .run_if(component_changed::<Position>().or(component_changed::<Velocity>()))
        .into_boxed_system();
    system.initialize(&mut world);

    let (_, allocations) = allocations_during(|| {
        system.run(&mut world);
        system.run(&mut world);
    });
    assert_eq!(allocations, 0);
    assert_eq!(world.resource::<Runs>().0, 1);
}
