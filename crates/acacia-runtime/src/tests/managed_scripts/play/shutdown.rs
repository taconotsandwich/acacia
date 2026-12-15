use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::managed_scripts::play::shutdown::{ManagedPlayShutdownSteps, run_managed_play_shutdown_sequence};

#[derive(Default)]
struct ShutdownSequenceState {
    steps: Vec<&'static str>,
    exit_status: i32,
}

fn run_test_shutdown_sequence(state: &mut ShutdownSequenceState) -> Result<usize, String> {
    run_managed_play_shutdown_sequence(
        state,
        ManagedPlayShutdownSteps::<ShutdownSequenceState, usize, String> {
            stop_services: Box::new(|state| {
                state.steps.push("stop-services");
                Ok(())
            }),
            teardown_gameplay: Box::new(|state| {
                state.steps.push("teardown-gameplay");
                Ok(7)
            }),
            recover_gameplay: Box::new(|state| {
                state.steps.push("recover-gameplay");
                Ok(())
            }),
            stop_reactivated_services: Box::new(|state| {
                state.steps.push("post-stop-services");
                Ok(())
            }),
            reset_native_state: Box::new(|state| {
                state.steps.push("reset-native-state");
                Ok(())
            }),
            invoke_managed_exit: Box::new(|state| {
                state.steps.push("invoke-managed-exit");
                if state.exit_status == 0 {
                    Ok(())
                } else {
                    Err(format!("exit failed with {}", state.exit_status))
                }
            }),
            shutdown_runtime: Box::new(|state| {
                state.steps.push("shutdown-runtime");
                Ok(())
            }),
            complete: Box::new(|state| {
                state.steps.push("complete");
                Ok(())
            }),
        },
    )
}

#[test]
fn shutdown_sequence_orders_exit_and_keeps_failure_retryable() {
    let mut state = ShutdownSequenceState {
        exit_status: 29,
        ..ShutdownSequenceState::default()
    };
    assert_eq!(
        run_test_shutdown_sequence(&mut state),
        Err("exit failed with 29".to_string())
    );
    assert_eq!(
        state.steps,
        [
            "stop-services",
            "teardown-gameplay",
            "post-stop-services",
            "reset-native-state",
            "invoke-managed-exit",
        ]
    );

    state.steps.clear();
    state.exit_status = 0;
    assert_eq!(run_test_shutdown_sequence(&mut state), Ok(7));
    assert_eq!(
        state.steps,
        [
            "stop-services",
            "teardown-gameplay",
            "post-stop-services",
            "reset-native-state",
            "invoke-managed-exit",
            "shutdown-runtime",
            "complete",
        ]
    );
    state.steps.clear();
    assert_eq!(run_test_shutdown_sequence(&mut state), Ok(7));
}

#[derive(Default)]
struct ShutdownGateState {
    steps: Vec<&'static str>,
    fail_step: Option<&'static str>,
}

fn shutdown_gate_step(state: &mut ShutdownGateState, step: &'static str) -> Result<(), String> {
    state.steps.push(step);
    if state.fail_step == Some(step) {
        Err(format!("{step} failed"))
    } else {
        Ok(())
    }
}

fn run_shutdown_gate_sequence(state: &mut ShutdownGateState) -> Result<usize, String> {
    run_managed_play_shutdown_sequence(
        state,
        ManagedPlayShutdownSteps::<ShutdownGateState, usize, String> {
            stop_services: Box::new(|state| shutdown_gate_step(state, "initial-stop")),
            teardown_gameplay: Box::new(|state| {
                shutdown_gate_step(state, "teardown")?;
                if state.fail_step == Some("recover") {
                    return Err("teardown failed".to_string());
                }
                Ok(7)
            }),
            recover_gameplay: Box::new(|state| shutdown_gate_step(state, "recover")),
            stop_reactivated_services: Box::new(|state| shutdown_gate_step(state, "post-stop")),
            reset_native_state: Box::new(|state| shutdown_gate_step(state, "reset")),
            invoke_managed_exit: Box::new(|state| shutdown_gate_step(state, "exit")),
            shutdown_runtime: Box::new(|state| shutdown_gate_step(state, "runtime")),
            complete: Box::new(|state| shutdown_gate_step(state, "complete")),
        },
    )
}

#[test]
fn shutdown_stage_failures_stop_at_retry_safe_boundaries() {
    let cases = [
        (
            "initial-stop",
            vec![
                "initial-stop",
                "recover",
                "post-stop",
                "reset",
                "exit",
                "runtime",
                "complete",
            ],
        ),
        (
            "teardown",
            vec![
                "initial-stop",
                "teardown",
                "recover",
                "post-stop",
                "reset",
                "exit",
                "runtime",
                "complete",
            ],
        ),
        ("recover", vec!["initial-stop", "teardown", "recover", "post-stop"]),
        ("post-stop", vec!["initial-stop", "teardown", "post-stop"]),
        ("reset", vec!["initial-stop", "teardown", "post-stop", "reset"]),
        ("exit", vec!["initial-stop", "teardown", "post-stop", "reset", "exit"]),
        (
            "runtime",
            vec!["initial-stop", "teardown", "post-stop", "reset", "exit", "runtime"],
        ),
        (
            "complete",
            vec![
                "initial-stop",
                "teardown",
                "post-stop",
                "reset",
                "exit",
                "runtime",
                "complete",
            ],
        ),
    ];

    for (fail_step, expected_steps) in cases {
        let mut state = ShutdownGateState {
            fail_step: Some(fail_step),
            ..ShutdownGateState::default()
        };
        let error = run_shutdown_gate_sequence(&mut state).expect_err("configured shutdown stage must fail");
        assert!(error.contains(fail_step) || fail_step == "recover");
        assert_eq!(state.steps, expected_steps);

        state.steps.clear();
        state.fail_step = None;
        assert_eq!(run_shutdown_gate_sequence(&mut state), Ok(7));
        assert_eq!(
            state.steps,
            [
                "initial-stop",
                "teardown",
                "post-stop",
                "reset",
                "exit",
                "runtime",
                "complete",
            ]
        );
    }
}

#[test]
fn shutdown_recovery_preserves_the_original_teardown_panic() {
    let mut state = ShutdownGateState::default();
    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = run_managed_play_shutdown_sequence(
            &mut state,
            ManagedPlayShutdownSteps::<ShutdownGateState, usize, String> {
                stop_services: Box::new(|state| shutdown_gate_step(state, "initial-stop")),
                teardown_gameplay: Box::new(|state| -> Result<usize, String> {
                    state.steps.push("teardown");
                    panic!("original teardown panic")
                }),
                recover_gameplay: Box::new(|state| -> Result<(), String> {
                    state.steps.push("recover");
                    panic!("recovery panic")
                }),
                stop_reactivated_services: Box::new(|state| shutdown_gate_step(state, "post-stop")),
                reset_native_state: Box::new(|state| shutdown_gate_step(state, "reset")),
                invoke_managed_exit: Box::new(|state| shutdown_gate_step(state, "exit")),
                shutdown_runtime: Box::new(|state| shutdown_gate_step(state, "runtime")),
                complete: Box::new(|state| shutdown_gate_step(state, "complete")),
            },
        );
    }))
    .expect_err("teardown panic must resume");
    assert_eq!(panic.downcast_ref::<&str>(), Some(&"original teardown panic"));
    assert_eq!(state.steps, ["initial-stop", "teardown", "recover", "post-stop"]);
}

#[test]
fn poisoned_managed_play_teardown_discards_live_scripts_and_clears_poison() {
    let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
    super::session::reset_generation_test_callbacks();
    acacia_scripting_core::script_fatal::clear();

    let mut world = acacia_ecs::World::new();
    super::session::start_test_generation(&mut world);
    let entity = world.spawn();
    let script_type_id = acacia_scripting_core::ScriptTypeId::from_raw_unchecked(31);
    super::session::register_generation_test_script(&mut world, script_type_id);
    super::session::attach_generation_test_script(&mut world, entity, script_type_id, 404);

    world.insert_resource(acacia_scripting_core::ScriptDispatchScope::new(
        acacia_script_cs::systems::run_script_dispatch_scope_dyn,
    ));
    let fatal = catch_unwind(AssertUnwindSafe(|| {
        crate::managed_scripts::run_registered_script_dispatch_scope(&mut world, |_| {
            acacia_scripting_core::script_fatal::report(acacia_scripting_core::script_fatal::EngineAccessFatal {
                violation: acacia_scripting_core::script_fatal::EngineAccessViolation::NoActiveWorld,
                entity_bits: super::entity_bits(entity),
                script_type_id: script_type_id.value(),
                message: "poisoned shutdown test fatal".to_string(),
            });
        })
    }));
    assert!(fatal.is_err());
    assert!(acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(
        &world
    ));

    let discarded =
        crate::managed_scripts::teardown_managed_play(&mut world).expect("poisoned managed play teardown must succeed");
    assert_eq!(discarded, 1);
    assert!(!acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(
        &world
    ));
    assert!(world.resource::<acacia_scripting_core::ManagedScriptStore>().is_empty());
    assert!(
        world
            .get_resource::<crate::managed_scripts::play::ManagedPlaySessionOwner>()
            .is_none()
    );
    assert!(
        world
            .get_resource::<crate::managed_scripts::play::ManagedWebRuntimeResource>()
            .is_none()
    );
}

#[cfg(feature = "acacia-http-server")]
mod http {
    use std::cell::Cell;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};

    use crate::managed_scripts::play::session::{
        invoke_managed_play_exit, reset_native_play_administrative_state, stop_native_play_services,
    };
    use crate::managed_scripts::play::shutdown::{ManagedPlayShutdownSteps, run_managed_play_shutdown_sequence};

    static SERVER: Mutex<Option<acacia_http_server::HttpServer>> = Mutex::new(None);
    static STATUS: AtomicI32 = AtomicI32::new(0);
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    static SAW_RUNNING: AtomicBool = AtomicBool::new(false);

    extern "C" fn enter(_buf_ptr: *const u8, _buf_len: i32, _out_buf_ptr: *mut *mut u8, _out_buf_len: *mut i32) -> i32 {
        0
    }

    extern "C" fn exit() -> i32 {
        CALLS.fetch_add(1, Ordering::SeqCst);
        let server = SERVER.lock().expect("HTTP exit test server");
        if server
            .as_ref()
            .is_some_and(|server| server.status().state != acacia_http_server::HttpServerState::Stopped)
        {
            SAW_RUNNING.store(true, Ordering::SeqCst);
        }
        STATUS.load(Ordering::SeqCst)
    }

    extern "C" fn transition() -> i32 {
        0
    }

    extern "C" fn free(_ptr: *mut u8) {}

    struct Guard(acacia_http_server::HttpServer);

    impl Drop for Guard {
        fn drop(&mut self) {
            let _ = self.0.stop();
            *SERVER.lock().expect("HTTP exit test server") = None;
        }
    }

    #[test]
    fn native_http_is_stopped_before_managed_exit_and_retry_is_idempotent() {
        let _managed_play_guard = crate::managed_scripts::test_support::enter_managed_play_test();
        let server = acacia_http_server::HttpServer::new();
        server
            .start(acacia_http_server::HttpServerConfig::localhost(0))
            .expect("start HTTP exit test server");
        let _cleanup = Guard(server.clone());
        *SERVER.lock().expect("HTTP exit test server") = Some(server.clone());
        CALLS.store(0, Ordering::SeqCst);
        SAW_RUNNING.store(false, Ordering::SeqCst);
        STATUS.store(31, Ordering::SeqCst);

        let mut world = acacia_ecs::World::new();
        world.insert_resource(server);
        world.insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
            enter,
            begin_generation: transition,
            begin_exit: transition,
            exit,
            free,
        });
        let shutdowns = Cell::new(0usize);
        let completions = Cell::new(0usize);
        let mut run = || {
            run_managed_play_shutdown_sequence(
                &mut world,
                ManagedPlayShutdownSteps::<acacia_ecs::World, usize> {
                    stop_services: Box::new(stop_native_play_services),
                    teardown_gameplay: Box::new(|world| {
                        assert_eq!(
                            world.resource::<acacia_http_server::HttpServer>().status().state,
                            acacia_http_server::HttpServerState::Stopped,
                            "HTTP server remained active during gameplay teardown"
                        );
                        Ok(11)
                    }),
                    recover_gameplay: Box::new(|_| Ok(())),
                    stop_reactivated_services: Box::new(stop_native_play_services),
                    reset_native_state: Box::new(|_| reset_native_play_administrative_state()),
                    invoke_managed_exit: Box::new(invoke_managed_play_exit),
                    shutdown_runtime: Box::new(|_| {
                        shutdowns.set(shutdowns.get() + 1);
                        Ok(())
                    }),
                    complete: Box::new(|_| {
                        completions.set(completions.get() + 1);
                        Ok(())
                    }),
                },
            )
        };

        let error = run().unwrap_err();
        assert!(matches!(
            error,
            crate::ManagedPlayShutdownError::ExitFailed { code: 31 }
        ));
        assert_eq!(
            error.to_string(),
            "managed administrative play exit failed with code 31"
        );
        assert_eq!(CALLS.load(Ordering::SeqCst), 1);
        assert_eq!(shutdowns.get(), 0);
        assert_eq!(completions.get(), 0);
        assert!(!SAW_RUNNING.load(Ordering::SeqCst));

        STATUS.store(0, Ordering::SeqCst);
        assert_eq!(run().unwrap(), 11);
        assert_eq!(run().unwrap(), 11);
        assert_eq!(CALLS.load(Ordering::SeqCst), 3);
        assert_eq!(shutdowns.get(), 2);
        assert_eq!(completions.get(), 2);
        assert!(!SAW_RUNNING.load(Ordering::SeqCst));
    }
}
