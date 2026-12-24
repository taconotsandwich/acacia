//! `TaskWorld`: reads, immediate writes, and writes handed to a sink in order.

use std::cell::RefCell;

use acacia_app::{App, Plugin};
use acacia_ecs::{World, WorldAccess};

use super::Log;
use crate::BehaviorPlugin;
use crate::engine::{NativeTaskSet, TaskCommand, TaskWorld};

#[derive(Debug, Default, PartialEq)]
struct Speed(f32);

impl acacia_ecs::Resource for Speed {}

fn logged_world() -> (World, acacia_core::Entity) {
    let mut world = World::new();
    world.register_component::<Log>("Log");
    let entity = world.spawn();
    world.add_component(entity, Log::default());
    (world, entity)
}

fn push(line: &'static str) -> impl FnOnce(&mut Log) + Send + Sync + 'static {
    move |log: &mut Log| log.0.push(line.to_string())
}

#[test]
fn an_immediate_write_lands_when_it_is_made() {
    let (mut world, entity) = logged_world();
    world.insert_resource(Speed(2.0));
    let tasks = TaskWorld::immediate(WorldAccess::from_shared(&world));

    tasks.write::<Log>(entity, push("first"));
    assert_eq!(
        tasks.component::<Log>(entity).map(|log| log.0.clone()),
        Some(vec!["first".to_string()])
    );
    tasks.write::<Log>(entity, push("second"));

    assert_eq!(tasks.resource::<Speed>().as_deref(), Some(&Speed(2.0)));
    assert!(tasks.resource::<NativeTaskSet>().is_none());
    let missing = world.spawn();
    let tasks = TaskWorld::immediate(WorldAccess::from_shared(&world));
    tasks.write::<Log>(missing, push("lost"));
    assert!(tasks.component::<Log>(missing).is_none());
    assert_eq!(
        tasks.component::<Log>(entity).map(|log| log.0.clone()),
        Some(vec!["first".to_string(), "second".to_string()])
    );
}

#[test]
fn deferred_writes_reach_the_sink_in_order_and_land_when_applied() {
    let (mut world, entity) = logged_world();
    let commands: RefCell<Vec<TaskCommand>> = RefCell::new(Vec::new());
    let sink = |command: TaskCommand| commands.borrow_mut().push(command);
    {
        let tasks = TaskWorld::deferred(WorldAccess::from_shared(&world), &sink);
        tasks.write::<Log>(entity, push("first"));
        tasks.write::<Log>(entity, push("second"));
        assert_eq!(tasks.component::<Log>(entity).map(|log| log.0.len()), Some(0));
    }
    assert_eq!(commands.borrow().len(), 2);

    for command in commands.take() {
        command(&mut world);
    }

    let log = world.get_component::<Log>(entity).expect("the entity logs");
    assert_eq!(log.0, ["first", "second"]);
}

#[test]
fn a_task_tells_a_live_entity_from_one_that_is_gone() {
    let (mut world, entity) = logged_world();
    let gone = world.spawn();
    world.despawn(gone);
    let tasks = TaskWorld::immediate(WorldAccess::from_shared(&world));

    assert!(tasks.is_alive(entity));
    assert!(!tasks.is_alive(gone));
}

#[test]
fn a_deferred_write_to_an_entity_without_the_component_does_nothing() {
    let (mut world, _) = logged_world();
    let bare = world.spawn();
    let commands: RefCell<Vec<TaskCommand>> = RefCell::new(Vec::new());
    let sink = |command: TaskCommand| commands.borrow_mut().push(command);
    TaskWorld::deferred(WorldAccess::from_shared(&world), &sink).write::<Log>(bare, push("lost"));

    for command in commands.take() {
        command(&mut world);
    }

    assert!(world.get_component::<Log>(bare).is_none());
}

#[test]
fn the_behavior_plugin_starts_every_world_with_no_native_task_types() {
    let mut app = App::new();
    BehaviorPlugin.build(&mut app);

    let set = app
        .world
        .get_resource::<NativeTaskSet>()
        .expect("the plugin inserts the set");
    assert!(set.is_empty());
}
