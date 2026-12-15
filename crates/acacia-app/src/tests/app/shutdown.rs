use alloc::{string::ToString, sync::Arc, vec, vec::Vec};
use std::sync::Mutex;

use acacia_ecs::World;

use super::super::App;
#[cfg(feature = "std")]
use super::super::ShutdownHookFailureKind;

#[test]
fn shutdown_runs_hooks_once_in_reverse_registration_order() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let first_calls = Arc::clone(&calls);
    let second_calls = Arc::clone(&calls);

    let mut app = App::new();
    app.add_shutdown_hook("first", move |_| {
        first_calls.lock().unwrap().push("first");
        Ok(())
    });
    app.add_shutdown_hook("second", move |_| {
        second_calls.lock().unwrap().push("second");
        Ok(())
    });

    assert_eq!(app.shutdown(), Ok(()));
    assert_eq!(app.shutdown(), Ok(()));
    assert_eq!(*calls.lock().unwrap(), vec!["second", "first"]);
}

#[test]
#[cfg(feature = "std")]
fn shutdown_aggregates_errors_and_panics_while_running_every_hook() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let success_calls = Arc::clone(&calls);
    let error_calls = Arc::clone(&calls);
    let panic_calls = Arc::clone(&calls);

    let mut app = App::new();
    app.add_shutdown_hook("success", move |_| {
        success_calls.lock().unwrap().push("success");
        Ok(())
    });
    app.add_shutdown_hook("error", move |_| {
        error_calls.lock().unwrap().push("error");
        Err("could not flush".into())
    });
    app.add_shutdown_hook("panic", move |_| {
        panic_calls.lock().unwrap().push("panic");
        panic!("cleanup exploded")
    });

    let failure = app.shutdown().expect_err("two hooks should fail");

    assert_eq!(*calls.lock().unwrap(), vec!["panic", "error", "success"]);
    assert_eq!(failure.len(), 2);
    assert!(!failure.is_empty());
    assert_eq!(failure.failures()[0].name(), "panic");
    assert_eq!(failure.failures()[0].kind(), ShutdownHookFailureKind::Panic);
    assert_eq!(failure.failures()[0].message(), "cleanup exploded");
    assert_eq!(failure.failures()[1].name(), "error");
    assert_eq!(failure.failures()[1].kind(), ShutdownHookFailureKind::Error);
    assert_eq!(failure.failures()[1].message(), "could not flush");
    assert!(core::error::Error::source(&failure.failures()[1]).is_some());
    assert_eq!(
        failure.to_string(),
        "2 shutdown hook(s) failed; `panic` panicked: cleanup exploded; `error` returned an error: could not flush"
    );
}

#[test]
fn shutdown_returns_the_cached_failure_without_rerunning_hooks() {
    let calls = Arc::new(Mutex::new(0));
    let hook_calls = Arc::clone(&calls);

    let mut app = App::new();
    app.add_shutdown_hook("failing", move |_| {
        *hook_calls.lock().unwrap() += 1;
        Err("still failed".into())
    });

    let first = app.shutdown();
    let second = app.shutdown();

    assert_eq!(second, first);
    assert_eq!(*calls.lock().unwrap(), 1);
}

#[test]
#[should_panic(expected = "cannot register shutdown hook `late` after shutdown")]
fn shutdown_rejects_hook_registration_after_completion() {
    let mut app = App::new();
    app.shutdown().unwrap();
    app.add_shutdown_hook("late", |_| Ok(()));
}

#[test]
fn build_schedule_preserves_shutdown_hooks_in_world() {
    let calls = Arc::new(Mutex::new(0));
    let hook_calls = Arc::clone(&calls);
    let mut world = World::new();

    let schedule = App::build_schedule(&mut world, |app| {
        app.add_shutdown_hook("built", move |_| {
            *hook_calls.lock().unwrap() += 1;
            Ok(())
        });
    });
    let mut app = App { world, schedule };

    assert_eq!(app.shutdown(), Ok(()));
    assert_eq!(*calls.lock().unwrap(), 1);
}
