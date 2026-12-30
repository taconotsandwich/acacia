use crate::play_loop::PlayLoop;
use crate::workloads::play_loop::*;
use acacia_asset::RuntimeRole;
use acacia_core::CursorLockMode;
use acacia_editor_play::backend_contract::ROOT_NODE_NAME;
use acacia_editor_play::ipc::{Request, Response};
use acacia_editor_play::{
    PlayCursor, PlayError, PlayInput, PlayLaunchValue, PlayRunMode, PlayTextInput, PlayWorldQuery, ScriptReloadResult,
};
use acacia_scripting_core::ScriptReloadMode;
use std::{thread, time::Duration};

#[test]
fn running_play_advances_with_no_step() {
    crate::workloads::play_loop::run(false);
}

#[test]
fn paused_play_advances_only_on_step() {
    let mut served = Served::start(TickingBackend {
        frame_rate: Some(1000),
        ..TickingBackend::default()
    });
    served.enter();

    thread::sleep(Duration::from_millis(30));
    assert_eq!(served.poll().frame, 0, "a session starts paused");
    match served.call(Request::Step { frames: 2 }) {
        Response::Step(Ok(result)) => assert_eq!(result.frame, 2),
        other => panic!("expected the step result, got {other:?}"),
    }
    assert_eq!(served.poll().frame, 2);

    served.set_run_mode(PlayRunMode::Running);
    match served.call(Request::Step { frames: 1 }) {
        Response::Step(Err(PlayError::Backend(message))) => {
            assert!(message.contains("only while Play is paused"), "{message}");
        }
        other => panic!("a step while running must be refused, got {other:?}"),
    }
    served.set_run_mode(PlayRunMode::Paused);
    let paused_at = served.poll().frame;
    thread::sleep(Duration::from_millis(30));
    assert_eq!(served.poll().frame, paused_at, "a paused game stays put");

    let backend = served.finish();
    assert_eq!(backend.steps.first(), Some(&2), "the host's step came first");
    assert_eq!(backend.frame, paused_at);
}

#[test]
fn a_poll_carries_what_the_running_game_failed_to_decode_once() {
    let mut served = Served::start(TickingBackend {
        frame_rate: Some(1000),
        fail_to_decode_on_frame: Some(2),
        ..TickingBackend::default()
    });
    served.enter();

    served.set_run_mode(PlayRunMode::Running);
    let seen = served.poll_until(|progress| progress.frame >= 3);
    served.set_run_mode(PlayRunMode::Paused);
    let after = served.poll();

    let failed: Vec<_> = seen
        .iter()
        .chain([&after])
        .flat_map(|progress| &progress.failed_loads)
        .collect();
    assert_eq!(failed, [&failed_load(2)], "a failed load reaches the editor once");
    served.finish();
}

#[test]
fn a_step_answer_carries_what_the_loop_failed_to_decode_before_it() {
    let mut backend = TickingBackend {
        fail_to_decode_on_frame: Some(1),
        ..TickingBackend::default()
    };
    let mut play_loop = PlayLoop::new(RuntimeRole::Client, None);
    let entered = play_loop.handle(
        Request::Enter {
            world: acacia_editor_play::backend_contract::minimal_world(),
            project_root: "/projects/demo".into(),
            launch_values: Vec::new(),
            unloaded_components: Vec::new(),
        },
        &mut backend,
    );
    assert!(
        matches!(entered, Response::Entered { result: Ok(_), .. }),
        "{entered:?}"
    );

    play_loop.handle(
        Request::SetRunMode {
            mode: PlayRunMode::Running,
        },
        &mut backend,
    );
    play_loop.tick_if_due(&mut backend);
    play_loop.handle(
        Request::SetRunMode {
            mode: PlayRunMode::Paused,
        },
        &mut backend,
    );
    backend.fail_to_decode_on_frame = Some(2);

    match play_loop.handle(Request::Step { frames: 1 }, &mut backend) {
        Response::Step(Ok(result)) => assert_eq!(
            result.failed_loads,
            [failed_load(1), failed_load(2)],
            "the tick's failed load comes first, then the step's own"
        ),
        other => panic!("expected the step result, got {other:?}"),
    }
}

#[test]
fn polls_carry_each_value_the_running_game_publishes_once_and_in_order() {
    let mut served = Served::start(TickingBackend {
        frame_rate: Some(1000),
        publishes: true,
        ..TickingBackend::default()
    });
    served.enter();

    served.set_run_mode(PlayRunMode::Running);
    let seen = served.poll_until(|progress| progress.frame >= 3);
    served.set_run_mode(PlayRunMode::Paused);
    let after = served.poll();

    let published: Vec<_> = seen
        .iter()
        .chain([&after])
        .flat_map(|progress| progress.published_values.clone())
        .collect();
    let expected: Vec<_> = (1..=after.frame).map(published_frame).collect();
    assert_eq!(values(&published), values(&expected));
    served.finish();
}

/// The text of `published`, which the values' own `Debug` leaves out.
fn values(published: &[PlayLaunchValue]) -> Vec<(&str, &str)> {
    published
        .iter()
        .map(|published| (published.key.as_str(), published.value.as_str()))
        .collect()
}

/// Enter a session on `play_loop`, and answer with what the game published
/// while it entered.
fn enter(play_loop: &mut PlayLoop, backend: &mut TickingBackend) -> Vec<PlayLaunchValue> {
    let request = Request::Enter {
        world: acacia_editor_play::backend_contract::minimal_world(),
        project_root: "/projects/demo".into(),
        launch_values: Vec::new(),
        unloaded_components: Vec::new(),
    };
    match play_loop.handle(request, backend) {
        Response::Entered { result: Ok(result), .. } => result.published_values,
        other => panic!("expected the enter result, got {other:?}"),
    }
}

/// Run the game for one frame of its own loop.
fn run_one_frame(play_loop: &mut PlayLoop, backend: &mut TickingBackend) {
    let set_mode = |play_loop: &mut PlayLoop, mode| {
        play_loop.handle(Request::SetRunMode { mode }, &mut TickingBackend::default());
    };
    set_mode(play_loop, PlayRunMode::Running);
    play_loop.tick_if_due(backend);
    set_mode(play_loop, PlayRunMode::Paused);
}

#[test]
fn a_step_answer_carries_what_the_loop_published_before_it() {
    let mut backend = TickingBackend {
        publishes: true,
        ..TickingBackend::default()
    };
    let mut play_loop = PlayLoop::new(RuntimeRole::Client, None);
    assert_eq!(values(&enter(&mut play_loop, &mut backend)), [("game.frame", "0")]);
    run_one_frame(&mut play_loop, &mut backend);

    match play_loop.handle(Request::Step { frames: 1 }, &mut backend) {
        Response::Step(Ok(result)) => assert_eq!(
            values(&result.published_values),
            [("game.frame", "1"), ("game.frame", "2")],
            "the tick's value comes first, then the step's own"
        ),
        other => panic!("expected the step result, got {other:?}"),
    }
}

#[test]
fn an_entry_is_answered_with_the_role_the_program_plays() {
    for role in [RuntimeRole::Client, RuntimeRole::Server] {
        let mut play_loop = PlayLoop::new(role, None);
        let request = Request::Enter {
            world: acacia_editor_play::backend_contract::minimal_world(),
            project_root: "/projects/demo".into(),
            launch_values: Vec::new(),
            unloaded_components: Vec::new(),
        };

        let answer = play_loop.handle(request, &mut TickingBackend::default());

        match answer {
            Response::Entered { role: stated, .. } => assert_eq!(stated, role),
            other => panic!("expected the enter result, got {other:?}"),
        }
    }
}

#[test]
fn a_session_is_not_answered_with_the_values_of_the_one_before_it() {
    let mut backend = TickingBackend {
        publishes: true,
        ..TickingBackend::default()
    };
    let mut play_loop = PlayLoop::new(RuntimeRole::Client, None);
    enter(&mut play_loop, &mut backend);
    run_one_frame(&mut play_loop, &mut backend);

    assert_eq!(values(&enter(&mut play_loop, &mut backend)), [("game.frame", "0")]);
}

#[test]
fn a_script_panic_stops_ticking_and_surfaces_through_poll() {
    let mut served = Served::start(TickingBackend {
        frame_rate: Some(1000),
        panic_on_frame: Some(3),
        ..TickingBackend::default()
    });
    served.enter();

    served.set_run_mode(PlayRunMode::Running);
    let seen = served.poll_until(|progress| progress.runtime_error.is_some());

    let last = seen.last().expect("the poll that saw the panic");
    let error = last.runtime_error.as_deref().expect("the panic");
    assert!(error.contains("script panic on frame 3: boom"), "{error}");
    assert_eq!(last.frame, 2, "the panicking frame never completed");
    assert_eq!(messages(&seen), ["frame 1", "frame 2"]);

    thread::sleep(Duration::from_millis(20));
    let after = served.poll();
    assert_eq!(after.runtime_error, None, "a panic is reported once");
    assert_eq!(after.frame, 2);
    assert!(matches!(served.call(Request::IsActive), Response::Flag(false)));

    let backend = served.finish();
    assert_eq!(backend.steps, [1, 1, 1], "nothing ticks after the panic");
}

#[test]
fn a_poll_carries_the_world_it_asks_for_and_a_changed_camera_once() {
    let mut served = Served::start(TickingBackend {
        camera: Some("Camera2D".to_owned()),
        ..TickingBackend::default()
    });
    served.enter();

    let asked = match served.call(Request::Poll {
        world: Some(PlayWorldQuery::default()),
    }) {
        Response::Progress(Ok(progress)) => progress,
        other => panic!("expected the progress since the last poll, got {other:?}"),
    };
    let diff = match asked.world {
        Some(Ok(diff)) => diff,
        other => panic!("the poll asked for the world, got {other:?}"),
    };
    assert!(diff.reset, "a diff from revision 0 holds the whole world");
    assert_eq!(&*diff.nodes[0].name, ROOT_NODE_NAME);
    assert_eq!(asked.camera_status.as_deref(), Some("Camera2D"));

    let unasked = served.poll();
    assert!(unasked.world.is_none(), "a poll that asks for no world");
    assert_eq!(unasked.camera_status, None, "an unchanged camera is not reported again");

    served.enter_again();
    assert_eq!(
        served.poll().camera_status.as_deref(),
        Some("Camera2D"),
        "a new session reports its camera"
    );
    served.finish();
}

#[test]
fn a_poll_reports_the_cursor_the_game_asks_for_once_it_changes() {
    let locked = PlayCursor {
        visible: false,
        lock: CursorLockMode::Locked,
        ..PlayCursor::FREE
    };
    let mut served = Served::start(TickingBackend {
        cursor: locked,
        ..TickingBackend::default()
    });
    served.enter();

    assert_eq!(served.poll().cursor, Some(locked));
    assert_eq!(served.poll().cursor, None, "an unchanged cursor is not reported again");
    served.enter_again();
    assert_eq!(served.poll().cursor, Some(locked), "a new session reports its cursor");
    served.finish();
}

#[test]
fn a_poll_reports_the_text_input_the_game_asks_for_once_it_changes() {
    let typing = PlayTextInput {
        enabled: true,
        candidate_area: Some([0.25, 0.75, 0.0, 0.05]),
    };
    let mut served = Served::start(TickingBackend {
        text_input: typing,
        ..TickingBackend::default()
    });
    served.enter();

    assert_eq!(served.poll().text_input, Some(typing));
    assert_eq!(
        served.poll().text_input,
        None,
        "an unchanged text input is not reported again"
    );
    served.enter_again();
    assert_eq!(
        served.poll().text_input,
        Some(typing),
        "a new session reports its text input"
    );
    served.finish();
}

/// The editor forgets what it heard of the game when it reloads the scripts,
/// so the loop reports all of it again, unchanged as it is.
#[test]
fn a_poll_after_a_script_reload_reports_the_camera_the_cursor_and_the_text_input_again() {
    let locked = PlayCursor {
        visible: false,
        lock: CursorLockMode::Locked,
        ..PlayCursor::FREE
    };
    let typing = PlayTextInput {
        enabled: true,
        candidate_area: None,
    };
    let mut served = Served::start(TickingBackend {
        camera: Some("Camera2D".to_owned()),
        cursor: locked,
        text_input: typing,
        reload: Some(ScriptReloadResult {
            mode: ScriptReloadMode::Patch,
            message: "patched the scripts".to_owned(),
        }),
        ..TickingBackend::default()
    });
    served.enter();
    served.poll();
    let settled = served.poll();
    assert_eq!(
        (settled.camera_status, settled.cursor, settled.text_input),
        (None, None, None),
        "nothing changed since the first poll"
    );

    match served.call(Request::ReloadScripts {
        project_root: "/projects/demo".into(),
    }) {
        Response::ReloadScripts(Ok(_)) => {}
        other => panic!("expected the scripts reloaded, got {other:?}"),
    }

    let reloaded = served.poll();
    assert_eq!(reloaded.camera_status.as_deref(), Some("Camera2D"));
    assert_eq!(reloaded.cursor, Some(locked));
    assert_eq!(reloaded.text_input, Some(typing));
    served.finish();
}

/// A refused reload leaves the running game as it is, so the loop keeps what
/// the editor already holds of its camera, cursor and text input.
#[test]
fn a_poll_after_a_refused_script_reload_keeps_the_camera_the_cursor_and_the_text_input() {
    let locked = PlayCursor {
        visible: false,
        lock: CursorLockMode::Locked,
        ..PlayCursor::FREE
    };
    let typing = PlayTextInput {
        enabled: true,
        candidate_area: None,
    };
    let mut served = Served::start(TickingBackend {
        camera: Some("Camera2D".to_owned()),
        cursor: locked,
        text_input: typing,
        reload: None,
        ..TickingBackend::default()
    });
    served.enter();
    served.poll();
    let settled = served.poll();
    assert_eq!(
        (settled.camera_status, settled.cursor, settled.text_input),
        (None, None, None),
        "nothing changed since the first poll"
    );

    match served.call(Request::ReloadScripts {
        project_root: "/projects/demo".into(),
    }) {
        Response::ReloadScripts(Err(_)) => {}
        other => panic!("expected the reload refused, got {other:?}"),
    }

    let after = served.poll();
    assert_eq!(
        (after.camera_status, after.cursor, after.text_input),
        (None, None, None),
        "a refused reload did not reset what the editor already holds"
    );
    served.finish();
}

/// The editor frees the game's cursor itself, so the loop reports the cursor
/// the game asks for after that even when it is the one it held before.
#[test]
fn a_poll_after_the_editor_frees_the_cursor_reports_the_game_holding_it_again() {
    let locked = PlayCursor {
        visible: false,
        lock: CursorLockMode::Locked,
        ..PlayCursor::FREE
    };
    let mut served = Served::start(TickingBackend {
        cursor: locked,
        ..TickingBackend::default()
    });
    served.enter();
    assert_eq!(served.poll().cursor, Some(locked));

    served.send(Request::Input(PlayInput::FreeCursor));
    let progress = served.poll();
    assert_eq!(progress.cursor, Some(locked));
    assert!(progress.logs.is_empty(), "{:?}", progress.logs);
    served.finish();
}

#[test]
fn shutdown_ends_the_loop_while_running() {
    let mut served = Served::start(TickingBackend {
        frame_rate: Some(1000),
        ..TickingBackend::default()
    });
    served.enter();
    served.set_run_mode(PlayRunMode::Running);
    served.poll_until(|progress| progress.frame >= 1);

    assert!(matches!(served.call(Request::Shutdown), Response::ShutdownAck));
    let backend = served.finish();
    assert!(backend.frame >= 1);
}
