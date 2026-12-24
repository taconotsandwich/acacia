//! When a system sees a resource as changed.

use super::*;
use crate::resource::Resource;
use crate::system::{IntoSystem, System};

struct Score(u32);
impl Resource for Score {}

/// What each run of the reading systems saw.
#[derive(Default)]
struct Seen(Vec<bool>);
impl Resource for Seen {}

fn look(score: Res<'_, Score>, mut seen: ResMut<'_, Seen>) {
    seen.0.push(score.is_changed());
}

fn look_if_there(score: Option<Res<'_, Score>>, mut seen: ResMut<'_, Seen>) {
    seen.0.push(score.is_some_and(|score| score.is_changed()));
}

fn world() -> World {
    let mut world = World::new();
    world.insert_resource(Score(1));
    world.insert_resource(Seen::default());
    world
}

fn system<P, S: IntoSystem<P>>(world: &mut World, system: S) -> S::System {
    let mut system = system.into_system();
    system.initialize(world);
    system
}

fn seen(world: &World) -> Vec<bool> {
    world.resource::<Seen>().0.clone()
}

#[test]
fn a_resource_is_changed_on_the_first_run_and_after_a_write() {
    let mut world = world();
    let mut reader = system(&mut world, look);
    reader.run(&mut world);
    reader.run(&mut world);
    world.resource_mut::<Score>().0 = 2;
    reader.run(&mut world);
    reader.run(&mut world);
    assert_eq!(seen(&world), [true, false, true, false]);
}

#[test]
fn a_system_that_only_reads_its_exclusive_resource_leaves_it_unchanged() {
    let mut world = world();
    let mut reader = system(&mut world, look);
    let mut borrower = system(&mut world, |score: ResMut<'_, Score>| assert_eq!(score.0, 1));
    let mut writer = system(&mut world, |mut score: ResMut<'_, Score>| score.0 += 1);
    reader.run(&mut world);
    borrower.run(&mut world);
    reader.run(&mut world);
    writer.run(&mut world);
    reader.run(&mut world);
    assert_eq!(seen(&world), [true, false, true]);
}

#[test]
fn a_system_does_not_see_its_own_write_on_its_next_run() {
    let mut world = world();
    let mut writer = system(
        &mut world,
        |mut score: ResMut<'_, Score>, mut seen: ResMut<'_, Seen>| {
            seen.0.push(score.is_changed());
            if score.0 == 1 {
                score.0 = 2;
                seen.0.push(score.is_changed());
            }
        },
    );
    writer.run(&mut world);
    writer.run(&mut world);
    world.resource_mut::<Score>().0 = 1;
    writer.run(&mut world);
    assert_eq!(seen(&world), [true, true, false, true, true]);
}

#[test]
fn a_write_reaches_only_the_readers_of_that_resource() {
    struct Other;
    impl Resource for Other {}

    let mut world = world();
    world.insert_resource(Other);
    let mut reader = system(&mut world, look);
    reader.run(&mut world);
    let mut writer = system(&mut world, |mut other: ResMut<'_, Other>| *other = Other);
    writer.run(&mut world);
    reader.run(&mut world);
    assert_eq!(seen(&world), [true, false]);
}

#[test]
fn an_optional_resource_is_changed_when_it_comes_and_when_it_comes_back() {
    let mut world = world();
    let score = world.remove_resource::<Score>().unwrap();
    let mut reader = system(&mut world, look_if_there);
    reader.run(&mut world);
    world.insert_resource(score);
    reader.run(&mut world);
    reader.run(&mut world);
    let score = world.remove_resource::<Score>().unwrap();
    world.insert_resource(score);
    reader.run(&mut world);
    assert_eq!(seen(&world), [false, true, false, true]);
}

/// A snapshot has no resources and goes on from the clock of its world, so
/// what is put into it is new to a system that has run in the world.
#[test]
fn a_resource_put_into_a_snapshot_is_changed_for_a_system_that_ran_before() {
    let mut world = world();
    let mut reader = system(&mut world, look);
    reader.run(&mut world);
    reader.run(&mut world);
    assert_eq!(seen(&world), [true, false]);

    let mut snapshot = world.snapshot();
    snapshot.insert_resource(Score(1));
    snapshot.insert_resource(Seen::default());
    reader.run(&mut snapshot);
    reader.run(&mut snapshot);
    assert_eq!(seen(&snapshot), [true, false]);
}

#[test]
fn an_optional_exclusive_resource_tells_of_changes_too() {
    let mut world = world();
    let mut reader = system(
        &mut world,
        |score: Option<ResMut<'_, Score>>, mut seen: ResMut<'_, Seen>| {
            seen.0.push(score.is_some_and(|score| score.is_changed()));
        },
    );
    reader.run(&mut world);
    reader.run(&mut world);
    world.resource_mut::<Score>().0 = 2;
    reader.run(&mut world);
    assert_eq!(seen(&world), [true, false, true]);
}

#[test]
fn the_worlds_own_exclusive_access_marks_on_the_first_write() {
    let mut world = world();
    let mut reader = system(&mut world, look);
    reader.run(&mut world);

    assert_eq!(world.resource_mut::<Score>().0, 1);
    assert_eq!(world.get_resource_mut::<Score>().unwrap().0, 1);
    reader.run(&mut world);

    world.resource_mut::<Score>().0 = 2;
    reader.run(&mut world);

    world.get_resource_mut::<Score>().unwrap().0 = 3;
    reader.run(&mut world);
    assert_eq!(seen(&world), [true, false, true, true]);
}

#[test]
fn a_guard_taken_from_the_world_marks_on_write_or_when_it_is_unwrapped() {
    let mut world = world();
    let mut reader = system(&mut world, look);
    reader.run(&mut world);

    let guard = world.resources().borrow_mut::<Score>().unwrap();
    assert_eq!(guard.0, 1);
    assert!(!guard.is_changed());
    drop(guard);
    reader.run(&mut world);

    let mut guard = world.resources().borrow_mut::<Score>().unwrap();
    guard.0 = 2;
    assert!(guard.is_changed());
    drop(guard);
    reader.run(&mut world);

    drop(world.resources().borrow_mut::<Score>().unwrap().into_inner());
    reader.run(&mut world);
    assert_eq!(seen(&world), [true, false, true, true]);
}
