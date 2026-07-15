use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use acacia_app::App;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::{
    clear_world_ptr, current_world_address, set_world_ptr, with_world, with_world_mut,
};

use super::super::super::common::status_ok;
use super::super::super::net_status;
use super::super::super::tests::STANDALONE_TEST_GATE;
use super::super::{
    acacia_net_standalone_create, begin_managed_play_session, next_standalone_session_id,
    restore_standalone_session, shutdown_and_drop_standalone_session, ActiveStandaloneSessionLease,
    StandaloneSession, ACTIVE_STANDALONE_SESSION_COUNT, STANDALONE_SESSIONS,
    STANDALONE_SESSION_INVARIANT_BROKEN,
};
use super::{acacia_net_standalone_destroy, stop_and_destroy_all_standalone_sessions};

fn reset_standalone_test_state() {
    let registered = STANDALONE_SESSIONS.with(|sessions| sessions.borrow_mut().take());
    if let Some((handle, session)) = registered {
        let mut failures = Vec::new();
        shutdown_and_drop_standalone_session(handle, session, &mut failures);
        assert!(failures.is_empty(), "{}", failures.join("; "));
    }
    let _ = clear_world_ptr();
    ACTIVE_STANDALONE_SESSION_COUNT.store(0, Ordering::SeqCst);
    STANDALONE_SESSION_INVARIANT_BROKEN.store(false, Ordering::SeqCst);
    acacia_scripting_core::dispatch::finish_managed_play();
    acacia_scripting_core::dispatch::allow_managed_play_service_starts();
}

fn assert_accounting_poison_blocks_admission() {
    let error = begin_managed_play_session().expect_err("managed play must fail closed");
    assert!(error.contains("accounting invariant is broken"), "{error}");

    let mut handle = u64::MAX;
    assert_eq!(
        unsafe { acacia_net_standalone_create(&mut handle) },
        net_status::Transport
    );
    assert_eq!(handle, 0);
    assert!(peek_last_error().contains("accounting invariant is broken"));
}

fn counted_app(counter: &Arc<AtomicUsize>, hook_name: &'static str) -> Box<App> {
    let hook_counter = Arc::clone(counter);
    let mut app = Box::new(App::new());
    app.add_shutdown_hook(hook_name, move |_| {
        hook_counter.fetch_add(1, Ordering::SeqCst);
        Ok(())
    });
    app
}

fn register_test_session(app: Box<App>) -> u64 {
    let handle = next_standalone_session_id();
    let session = StandaloneSession::new(app)
        .ok()
        .expect("acquire standalone session lease");
    restore_standalone_session(handle, session);
    handle
}

#[test]
fn destroy_retries_without_shutdown_during_shared_world_borrow() {
    let _test_gate = STANDALONE_TEST_GATE.lock().unwrap();
    reset_standalone_test_state();

    let shutdown_calls = Arc::new(AtomicUsize::new(0));
    let mut app = counted_app(&shutdown_calls, "counted");
    let world_ptr: *mut acacia_ecs::World = &mut app.world;
    let world_address = world_ptr as usize;
    let mut handle = register_test_session(app);
    let registered_handle = handle;

    let status = with_world(|world| {
        assert_eq!(world as *const acacia_ecs::World as usize, world_address);
        let status = unsafe { acacia_net_standalone_destroy(&mut handle) };
        assert_eq!(current_world_address(), Some(world_address));
        status
    })
    .expect("standalone world must remain readable");

    assert_eq!(status, net_status::WorldUnavailable);
    assert_eq!(handle, registered_handle);
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 0);
    assert!(STANDALONE_SESSIONS.with(|sessions| sessions
        .borrow()
        .as_ref()
        .is_some_and(|(handle, _)| *handle == registered_handle)));
    assert_eq!(ACTIVE_STANDALONE_SESSION_COUNT.load(Ordering::SeqCst), 1);
    assert_eq!(current_world_address(), Some(world_address));
    assert!(peek_last_error().contains("retry after the active call returns"));

    assert_eq!(
        unsafe { acacia_net_standalone_destroy(&mut handle) },
        status_ok()
    );
    assert_eq!(handle, 0);
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);
    assert!(STANDALONE_SESSIONS.with(|sessions| sessions.borrow().is_none()));
    assert_eq!(ACTIVE_STANDALONE_SESSION_COUNT.load(Ordering::SeqCst), 0);
    assert!(with_world(|_| ()).is_none());
    acacia_scripting_core::error_buffer::acacia_clear_error();
}

#[test]
fn destroy_all_retains_borrowed_session_until_retry() {
    let _test_gate = STANDALONE_TEST_GATE.lock().unwrap();
    reset_standalone_test_state();

    let retained_shutdowns = Arc::new(AtomicUsize::new(0));
    let mut retained_app = counted_app(&retained_shutdowns, "retained");
    let retained_world: *mut acacia_ecs::World = &mut retained_app.world;
    let retained_world_address = retained_world as usize;
    let retained_handle = register_test_session(retained_app);

    let failure = with_world_mut(|world| {
        assert_eq!(
            world as *mut acacia_ecs::World as usize,
            retained_world_address
        );
        let failure = stop_and_destroy_all_standalone_sessions(Duration::from_secs(1));
        assert_eq!(current_world_address(), Some(retained_world_address));
        failure
    })
    .expect("standalone world must remain exclusively borrowed")
    .expect_err("the borrowed session must request a teardown retry");

    assert!(failure.contains(&retained_handle.to_string()), "{failure}");
    assert!(
        failure.contains("retry after the active call returns"),
        "{failure}"
    );
    assert_eq!(retained_shutdowns.load(Ordering::SeqCst), 0);
    STANDALONE_SESSIONS.with(|sessions| {
        let sessions = sessions.borrow();
        assert!(sessions
            .as_ref()
            .is_some_and(|(handle, _)| *handle == retained_handle));
    });
    assert_eq!(ACTIVE_STANDALONE_SESSION_COUNT.load(Ordering::SeqCst), 1);
    assert_eq!(current_world_address(), Some(retained_world_address));

    stop_and_destroy_all_standalone_sessions(Duration::from_secs(1))
        .expect("retry after the exclusive borrow must consume the retained session");
    assert_eq!(retained_shutdowns.load(Ordering::SeqCst), 1);
    assert!(STANDALONE_SESSIONS.with(|sessions| sessions.borrow().is_none()));
    assert_eq!(ACTIVE_STANDALONE_SESSION_COUNT.load(Ordering::SeqCst), 0);
    assert!(with_world(|_| ()).is_none());
}

#[test]
fn claimed_session_prevents_world_clear_or_replacement() {
    let _test_gate = STANDALONE_TEST_GATE.lock().unwrap();
    reset_standalone_test_state();

    let shutdown_calls = Arc::new(AtomicUsize::new(0));
    let mut app = counted_app(&shutdown_calls, "counted");
    let standalone_world: *mut acacia_ecs::World = &mut app.world;
    let mut handle = register_test_session(app);
    assert!(!clear_world_ptr());

    let mut ambient_world = acacia_ecs::World::new();
    let ambient_world_ptr = &mut ambient_world as *mut acacia_ecs::World;
    assert!(!set_world_ptr(ambient_world_ptr));
    assert_eq!(current_world_address(), Some(standalone_world as usize));

    assert_eq!(
        unsafe { acacia_net_standalone_destroy(&mut handle) },
        status_ok()
    );
    assert_eq!(handle, 0);
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);
    assert_eq!(ACTIVE_STANDALONE_SESSION_COUNT.load(Ordering::SeqCst), 0);
}

#[test]
fn creator_thread_exit_consumes_registered_sessions_and_count() {
    let _test_gate = STANDALONE_TEST_GATE.lock().unwrap();
    reset_standalone_test_state();

    let shutdown_calls = Arc::new(AtomicUsize::new(0));
    let thread_shutdown_calls = Arc::clone(&shutdown_calls);
    std::thread::spawn(move || {
        let app = counted_app(&thread_shutdown_calls, "thread-exit");
        register_test_session(app);
        assert!(STANDALONE_SESSIONS.with(|sessions| sessions.borrow().is_some()));
    })
    .join()
    .expect("standalone creator thread must exit cleanly");

    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);
    assert_eq!(ACTIVE_STANDALONE_SESSION_COUNT.load(Ordering::SeqCst), 0);
}

#[test]
fn creator_thread_exit_is_independent_of_tls_initialization_order() {
    let _test_gate = STANDALONE_TEST_GATE.lock().unwrap();
    reset_standalone_test_state();

    let shutdown_calls = Arc::new(AtomicUsize::new(0));
    let thread_shutdown_calls = Arc::clone(&shutdown_calls);
    std::thread::spawn(move || {
        STANDALONE_SESSIONS.with(|_| {});
        register_test_session(counted_app(&thread_shutdown_calls, "reverse-tls-order"));
    })
    .join()
    .expect("standalone creator thread must exit cleanly");

    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);
    assert_eq!(ACTIVE_STANDALONE_SESSION_COUNT.load(Ordering::SeqCst), 0);
    assert!(!STANDALONE_SESSION_INVARIANT_BROKEN.load(Ordering::SeqCst));
}

#[test]
fn creator_thread_leases_release_independently() {
    let _test_gate = STANDALONE_TEST_GATE.lock().unwrap();
    reset_standalone_test_state();

    let shutdown_calls = Arc::new(AtomicUsize::new(0));
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(2);
    let (first_exit_tx, first_exit_rx) = std::sync::mpsc::sync_channel(0);
    let (second_exit_tx, second_exit_rx) = std::sync::mpsc::sync_channel(0);
    let first_calls = Arc::clone(&shutdown_calls);
    let first_ready = ready_tx.clone();
    let first = std::thread::spawn(move || {
        register_test_session(counted_app(&first_calls, "first-thread"));
        first_ready.send(()).unwrap();
        first_exit_rx.recv().unwrap();
    });
    let second_calls = Arc::clone(&shutdown_calls);
    let second = std::thread::spawn(move || {
        register_test_session(counted_app(&second_calls, "second-thread"));
        ready_tx.send(()).unwrap();
        second_exit_rx.recv().unwrap();
    });

    ready_rx.recv().unwrap();
    ready_rx.recv().unwrap();
    assert_eq!(ACTIVE_STANDALONE_SESSION_COUNT.load(Ordering::SeqCst), 2);
    first_exit_tx.send(()).unwrap();
    first.join().unwrap();
    assert_eq!(ACTIVE_STANDALONE_SESSION_COUNT.load(Ordering::SeqCst), 1);
    assert!(!STANDALONE_SESSION_INVARIANT_BROKEN.load(Ordering::SeqCst));
    second_exit_tx.send(()).unwrap();
    second.join().unwrap();

    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 2);
    assert_eq!(ACTIVE_STANDALONE_SESSION_COUNT.load(Ordering::SeqCst), 0);
    assert!(!STANDALONE_SESSION_INVARIANT_BROKEN.load(Ordering::SeqCst));
}

#[test]
fn bulk_teardown_consumes_local_session_and_reports_foreign_owner() {
    let _test_gate = STANDALONE_TEST_GATE.lock().unwrap();
    reset_standalone_test_state();

    let shutdown_calls = Arc::new(AtomicUsize::new(0));
    let foreign_calls = Arc::clone(&shutdown_calls);
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(0);
    let (exit_tx, exit_rx) = std::sync::mpsc::sync_channel(0);
    let foreign = std::thread::spawn(move || {
        register_test_session(counted_app(&foreign_calls, "foreign-owner"));
        ready_tx.send(()).unwrap();
        exit_rx.recv().unwrap();
    });
    ready_rx.recv().unwrap();
    register_test_session(counted_app(&shutdown_calls, "local-owner"));
    assert_eq!(ACTIVE_STANDALONE_SESSION_COUNT.load(Ordering::SeqCst), 2);

    let failure = stop_and_destroy_all_standalone_sessions(Duration::from_secs(1))
        .expect_err("foreign session must be reported");
    assert!(
        failure.contains("1 standalone network session"),
        "{failure}"
    );
    assert!(STANDALONE_SESSIONS.with(|sessions| sessions.borrow().is_none()));
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);
    assert_eq!(ACTIVE_STANDALONE_SESSION_COUNT.load(Ordering::SeqCst), 1);
    assert!(!STANDALONE_SESSION_INVARIANT_BROKEN.load(Ordering::SeqCst));

    exit_tx.send(()).unwrap();
    foreign.join().unwrap();
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 2);
    assert_eq!(ACTIVE_STANDALONE_SESSION_COUNT.load(Ordering::SeqCst), 0);
    assert!(!STANDALONE_SESSION_INVARIANT_BROKEN.load(Ordering::SeqCst));
}

#[test]
fn retained_session_count_mismatch_poisons_future_admission() {
    let _test_gate = STANDALONE_TEST_GATE.lock().unwrap();
    reset_standalone_test_state();

    let mut app = Box::new(App::new());
    let world_address = (&mut app.world as *mut acacia_ecs::World) as usize;
    let handle = register_test_session(app);
    ACTIVE_STANDALONE_SESSION_COUNT.store(0, Ordering::SeqCst);

    let failure = with_world(|world| {
        assert_eq!(world as *const acacia_ecs::World as usize, world_address);
        stop_and_destroy_all_standalone_sessions(Duration::from_secs(1))
    })
    .expect("standalone world must be readable")
    .expect_err("retained session with a zero count must fail closed");
    assert!(
        failure.contains("count invariant was violated"),
        "{failure}"
    );
    assert!(STANDALONE_SESSIONS.with(|sessions| sessions
        .borrow()
        .as_ref()
        .is_some_and(|(registered, _)| *registered == handle)));
    assert!(STANDALONE_SESSION_INVARIANT_BROKEN.load(Ordering::SeqCst));
    assert_accounting_poison_blocks_admission();

    ACTIVE_STANDALONE_SESSION_COUNT.store(1, Ordering::SeqCst);
    STANDALONE_SESSION_INVARIANT_BROKEN.store(false, Ordering::SeqCst);
    stop_and_destroy_all_standalone_sessions(Duration::from_secs(1))
        .expect("repaired test state must tear down cleanly");
    reset_standalone_test_state();
    acacia_scripting_core::error_buffer::acacia_clear_error();
}

#[test]
fn active_session_count_overflow_poison_blocks_future_admission() {
    let _test_gate = STANDALONE_TEST_GATE.lock().unwrap();
    reset_standalone_test_state();
    ACTIVE_STANDALONE_SESSION_COUNT.store(u64::MAX, Ordering::SeqCst);

    assert!(ActiveStandaloneSessionLease::acquire().is_err());
    assert_eq!(
        ACTIVE_STANDALONE_SESSION_COUNT.load(Ordering::SeqCst),
        u64::MAX
    );
    assert!(STANDALONE_SESSION_INVARIANT_BROKEN.load(Ordering::SeqCst));
    assert_accounting_poison_blocks_admission();

    reset_standalone_test_state();
    acacia_scripting_core::error_buffer::acacia_clear_error();
}

#[test]
fn active_session_count_underflow_poison_blocks_future_admission() {
    let _test_gate = STANDALONE_TEST_GATE.lock().unwrap();
    reset_standalone_test_state();
    let lease = ActiveStandaloneSessionLease::acquire().expect("acquire active session lease");
    ACTIVE_STANDALONE_SESSION_COUNT.store(0, Ordering::SeqCst);

    drop(lease);
    assert_eq!(ACTIVE_STANDALONE_SESSION_COUNT.load(Ordering::SeqCst), 0);
    assert!(STANDALONE_SESSION_INVARIANT_BROKEN.load(Ordering::SeqCst));
    assert_accounting_poison_blocks_admission();

    reset_standalone_test_state();
    acacia_scripting_core::error_buffer::acacia_clear_error();
}
