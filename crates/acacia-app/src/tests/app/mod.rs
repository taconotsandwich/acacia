use acacia_ecs::{Event, IntoSystemConfig, Phase, Res, Resource, system::param::ResMut};

use super::*;
use crate::plugin::{Plugin, PluginGroup};

mod exit;
#[cfg(feature = "native-plugin-dylib")]
mod native_plugins;
mod shutdown;
mod signals;

struct Counter {
    value: u32,
}
impl Resource for Counter {}

struct MyEvent;
impl Event for MyEvent {}

#[test]
fn app_new_is_valid() {
    let app = App::new();
    assert_eq!(app.world.alive_count(), 0);
    assert!(app.world.get_resource::<crate::FrameDemand>().is_some());
}

#[test]
fn add_resource_accessible() {
    let mut app = App::new();
    app.add_resource(Counter { value: 42 });
    assert_eq!(app.world.resource::<Counter>().value, 42);
}

#[test]
fn add_system_and_update() {
    fn increment(mut counter: ResMut<Counter>) {
        counter.value += 1;
    }

    let mut app = App::new();
    app.add_resource(Counter { value: 0 });
    app.add_system(Phase::Update, increment);
    app.update();

    assert_eq!(app.world.resource::<Counter>().value, 1);
}

#[test]
fn a_configured_system_runs_under_its_condition() {
    fn increment(mut counter: ResMut<Counter>) {
        counter.value += 1;
    }

    let mut app = App::new();
    app.add_resource(Counter { value: 0 });
    app.add_system_config(
        Phase::Update,
        increment.run_if(|counter: Res<Counter>| counter.value < 2),
    );
    for _ in 0..4 {
        app.update();
    }

    assert_eq!(app.world.resource::<Counter>().value, 2);
}

#[test]
#[cfg(feature = "std")]
fn update_guarded_catches_panic_without_aborting() {
    fn boom(_c: ResMut<Counter>) {
        panic!("kaboom in a system");
    }

    let mut app = App::new();
    app.add_resource(Counter { value: 0 });
    app.add_system(Phase::Update, boom);

    // First tick: the panic is caught and its message surfaced.
    let err = app.update_guarded().expect_err("a panicking system must yield Err");
    assert!(err.message.contains("kaboom"), "got: {}", err.message);

    // The guard keeps catching on subsequent ticks instead of aborting the
    // process (the same `boom` system panics again).
    assert!(app.update_guarded().is_err());
}

#[test]
#[cfg(feature = "std")]
fn update_guarded_returns_ok_for_clean_tick() {
    fn increment(mut c: ResMut<Counter>) {
        c.value += 1;
    }

    let mut app = App::new();
    app.add_resource(Counter { value: 0 });
    app.add_system(Phase::Update, increment);
    app.update_guarded().expect("a clean tick returns Ok");
    assert_eq!(app.world.resource::<Counter>().value, 1);
}

#[test]
fn add_plugin_calls_build() {
    struct MyPlugin;
    impl Plugin for MyPlugin {
        fn build(&self, app: &mut App) {
            app.add_resource(Counter { value: 99 });
        }
    }

    let mut app = App::new();
    app.add_plugin(MyPlugin);
    assert_eq!(app.world.resource::<Counter>().value, 99);
}

#[test]
fn add_plugins_group() {
    struct MyGroup;
    impl PluginGroup for MyGroup {
        fn build(self, app: &mut App) {
            app.add_resource(Counter { value: 55 });
        }
    }

    let mut app = App::new();
    app.add_plugins(MyGroup);
    assert_eq!(app.world.resource::<Counter>().value, 55);
}

#[test]
fn update_runs_one_frame() {
    fn sys(mut c: ResMut<Counter>) {
        c.value += 1;
    }

    let mut app = App::new();
    app.add_resource(Counter { value: 0 });
    app.add_system(Phase::Update, sys);

    app.update();
    assert_eq!(app.world.resource::<Counter>().value, 1);

    app.update();
    assert_eq!(app.world.resource::<Counter>().value, 2);
}

#[test]
fn plugin_composability() {
    struct PluginA;
    impl Plugin for PluginA {
        fn build(&self, app: &mut App) {
            app.add_resource(Counter { value: 10 });
        }
    }

    struct PluginB;
    impl Plugin for PluginB {
        fn build(&self, app: &mut App) {
            fn double(mut c: ResMut<Counter>) {
                c.value *= 2;
            }
            app.add_system(Phase::Update, double);
        }
    }

    let mut app = App::new();
    app.add_plugin(PluginA);
    app.add_plugin(PluginB);
    app.update();

    assert_eq!(app.world.resource::<Counter>().value, 20);
}

#[test]
fn run_once_initializes_and_updates_one_frame() {
    fn sys(mut c: ResMut<Counter>) {
        c.value += 1;
    }

    let mut app = App::new();
    app.add_resource(Counter { value: 0 });
    app.add_system(Phase::Update, sys);
    app.run_once();

    assert_eq!(app.world.resource::<Counter>().value, 1);
}

#[test]
fn add_event_registers_event() {
    let mut app = App::new();
    app.add_event::<MyEvent>();
    app.world.send_event(MyEvent);
    let events = app.world.read_events::<MyEvent>();
    assert!(events.is_some());
}

#[test]
fn build_schedule_preserves_world() {
    let mut world = World::new();
    world.insert_resource(Counter { value: 10 });

    fn double(mut c: ResMut<Counter>) {
        c.value *= 2;
    }

    let mut schedule = App::build_schedule(&mut world, |app| {
        app.add_system(Phase::Update, double);
    });

    // World still has the resource
    assert_eq!(world.resource::<Counter>().value, 10);

    // Schedule runs against the world
    schedule.run_once(&mut world);
    assert_eq!(world.resource::<Counter>().value, 20);
}

#[cfg(feature = "native-plugin-dylib")]
mod plugin_notifier {
    use std::path::Path;
    use std::sync::Mutex;

    use super::super::{App, PluginLibraryNotifier};

    static REGISTER_LOG: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
    static UNREGISTER_LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

    // SAFETY: caller passes valid UTF-8 byte slices whose pointers live for
    // the duration of the call (matches the real notifier contract).
    unsafe extern "C" fn mock_register(name_ptr: *const u8, name_len: i32, path_ptr: *const u8, path_len: i32) {
        // SAFETY: the notifier passes `name_ptr` readable for `name_len` bytes
        // for the duration of the call.
        let name_bytes = unsafe { core::slice::from_raw_parts(name_ptr, name_len as usize) };
        let name = core::str::from_utf8(name_bytes).unwrap().to_string();
        // SAFETY: the notifier passes `path_ptr` readable for `path_len` bytes
        // for the duration of the call.
        let path_bytes = unsafe { core::slice::from_raw_parts(path_ptr, path_len as usize) };
        let path = core::str::from_utf8(path_bytes).unwrap().to_string();
        REGISTER_LOG.lock().unwrap().push((name, path));
    }

    // SAFETY: see `mock_register`.
    unsafe extern "C" fn mock_unregister(name_ptr: *const u8, name_len: i32) {
        // SAFETY: the notifier passes `name_ptr` readable for `name_len` bytes
        // for the duration of the call.
        let name_bytes = unsafe { core::slice::from_raw_parts(name_ptr, name_len as usize) };
        let name = core::str::from_utf8(name_bytes).unwrap().to_string();
        UNREGISTER_LOG.lock().unwrap().push(name);
    }

    #[test]
    fn notify_registered_marshals_name_and_path() {
        REGISTER_LOG.lock().unwrap().clear();

        let mut app = App::new();
        app.add_resource(PluginLibraryNotifier {
            register: Some(mock_register),
            unregister: Some(mock_unregister),
        });

        app.notify_plugin_registered("pathfinding", Path::new("/tmp/x"));

        let log = REGISTER_LOG.lock().unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].0, "pathfinding");
        // canonicalize of a nonexistent path falls back to the input.
        assert!(
            log[0].1.ends_with("/tmp/x"),
            "expected path to end with input, got {:?}",
            log[0].1
        );
    }

    #[test]
    fn notify_unregistered_marshals_name() {
        UNREGISTER_LOG.lock().unwrap().clear();

        let mut app = App::new();
        app.add_resource(PluginLibraryNotifier {
            register: Some(mock_register),
            unregister: Some(mock_unregister),
        });

        app.notify_plugin_unregistered("pathfinding");

        let log = UNREGISTER_LOG.lock().unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0], "pathfinding");
    }

    #[test]
    fn notify_is_noop_without_resource() {
        let mut app = App::new();
        // Must not panic when no PluginLibraryNotifier resource is present.
        app.notify_plugin_registered("x", Path::new("/tmp/y"));
        app.notify_plugin_unregistered("x");
    }

    #[test]
    fn notify_is_noop_with_none_hooks() {
        let mut app = App::new();
        app.add_resource(PluginLibraryNotifier {
            register: None,
            unregister: None,
        });
        // Must not panic when hooks are None.
        app.notify_plugin_registered("x", Path::new("/tmp/y"));
        app.notify_plugin_unregistered("x");
    }
}
