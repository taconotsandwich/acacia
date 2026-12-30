//! Several games in Play at once: what reaches all of them, what reaches the
//! one with the focus alone, and what the end of one does to the others.

use std::sync::{Arc, Mutex};

use acacia_asset::RuntimeRole;
use acacia_inspection::{InspectionRequest, InspectionUnavailable};
use acacia_project::play_plan::InstanceView;
use acacia_scripting_core::ScriptReloadMode;

use crate::play::frame_handles::SharedTextureMemory;
use crate::play::frame_ring::FrameRing;
use crate::play::{
    FrameDescriptor, LiveNodeEdit, NavBakeParams, PlayCursor, PlayError, PlayGamepadValue, PlayLog, PlaySessionState,
    PlayTextInput, PlayViewport, PlayWorldView,
};
use crate::session::fixture::{FixtureBackend, play_session};
use crate::session::{FrameSlotExportError, FrameSlotExporter, SessionPlayError};

use super::PlayInstanceStatus;

#[path = "play_instances/console.rs"]
mod console;
#[path = "play_instances/focus.rs"]
mod focus;
#[path = "play_instances/games.rs"]
mod games;
#[path = "play_instances/headless.rs"]
mod headless;
#[path = "play_instances/inspection.rs"]
mod inspection;
#[path = "play_instances/launch_values.rs"]
mod launch_values;
#[path = "play_instances/plans.rs"]
mod plans;
#[path = "play_instances/reload.rs"]
mod reload;
#[path = "play_instances/role_content.rs"]
mod role_content;
#[path = "play_instances/server.rs"]
mod server;
#[path = "play_instances/waiting.rs"]
mod waiting;

use games::{End, Game, NAMES, Play, authored_node, entered, failed_load, running_node};

use PlaySessionState::{Failed, Paused, Playing, Stopped, Stopping};

fn viewport(width: u32, height: u32) -> PlayViewport {
    PlayViewport {
        width,
        height,
        ..PlayViewport::default()
    }
}

/// A client with a window that waits for nothing.
fn status(name: &str, state: PlaySessionState, frame: u64) -> PlayInstanceStatus {
    PlayInstanceStatus {
        name: name.to_owned(),
        role: RuntimeRole::Client,
        state,
        frame,
        view: InstanceView::Window,
        waits_for: Vec::new(),
    }
}

/// The names of the games an answer blames, in their order.
fn blamed(answer: Result<(), SessionPlayError>) -> Vec<String> {
    match answer {
        Err(SessionPlayError::InstancesFailed(failures)) => failures.into_iter().map(|failure| failure.name).collect(),
        other => panic!("no game is blamed by {other:?}"),
    }
}

/// How often the console says `message`.
fn said(play: &Play, message: &str) -> usize {
    play.session
        .snapshot()
        .console_entries
        .iter()
        .filter(|entry| entry.message.contains(message))
        .count()
}

/// The assets whose failed load the session hands over.
fn handed_over(play: &mut Play) -> Vec<acacia_core::AssetId> {
    play.session
        .take_failed_loads()
        .into_iter()
        .map(|load| load.asset_id)
        .collect()
}

#[test]
fn play_starts_its_games_in_order_and_lets_go_of_all_but_the_first_when_it_ends() {
    let mut play = Play::with([Game::default(), Game::default(), Game::default()]);
    assert_eq!(play.session.play_instances(), []);
    assert_eq!(play.session.focused_play_instance(), None);

    for _ in 0..2 {
        play.enter().unwrap();

        assert_eq!(play.calls(), [entered(0, ""), entered(1, ""), entered(2, "")]);
        assert_eq!(play.session.play_session_state(), Playing);
        let started = NAMES.map(|name| status(name, Playing, 0));
        assert_eq!(play.session.play_instances(), started);
        assert_eq!(play.session.focused_play_instance(), Some(0));

        play.session.exit_play_mode().unwrap();

        assert_eq!(play.calls(), ["0 exit", "1 exit", "2 exit", "1 dropped", "2 dropped"]);
        assert_eq!(play.session.play_session_state(), Stopped);
        assert_eq!(play.session.play_instances(), []);
        assert_eq!(play.session.focused_play_instance(), None);
    }
}

#[test]
fn entering_play_starts_one_client() {
    let (_temp, mut session) = play_session(FixtureBackend::default());

    session.enter_play_mode().unwrap();

    assert_eq!(session.play_instances(), [status("client", Playing, 0)]);
}

#[test]
fn a_backend_that_runs_one_game_only_refuses_a_second_before_it_starts_any() {
    let mut play = Play::with([Game::default(), Game::default()]);
    play.run_one_game_only();

    let refusal = play.enter().unwrap_err();

    assert!(
        matches!(&refusal, PlayError::Backend(message) if message.contains("runs one game only")),
        "{refusal}"
    );
    assert!(play.calls().is_empty());
    assert_eq!(play.session.play_session_state(), Stopped);

    let mut alone = Play::with([Game::default()]);
    alone.run_one_game_only();
    alone.enter().unwrap();
    assert_eq!(alone.calls(), [entered(0, "")]);
}

#[test]
fn play_needs_a_game_to_start() {
    let mut play = Play::with([]);

    let refusal = play.session.enter_games(Vec::new()).unwrap_err();

    assert!(
        matches!(&refusal, PlayError::Backend(message) if message.contains("no game to start")),
        "{refusal}"
    );
    assert_eq!(play.session.play_session_state(), Stopped);
}

#[test]
fn a_game_that_cannot_start_stops_those_before_it_and_leaves_those_after_it() {
    let mut play = Play::with([Game::default(), Game::refusing("enter"), Game::default()]);

    let refusal = play.enter().unwrap_err();

    assert!(matches!(refusal, PlayError::Undecodable { .. }), "{refusal:?}");
    let stopped = ["0 exit", "1 dropped", "2 dropped"].map(str::to_owned);
    assert_eq!(play.calls(), [&[entered(0, ""), entered(1, "")], &stopped[..]].concat());
    assert_eq!(play.session.play_session_state(), Failed);
    assert!(!play.session.play_backend_active());
    assert_eq!(play.session.play_instances(), []);
    assert_eq!(handed_over(&mut play), [failed_load(1).asset_id]);

    play.change(1, |game| game.refuses.clear());
    play.enter().unwrap();
    assert_eq!(play.states(), [Playing, Playing, Playing]);
}

#[test]
fn a_game_that_does_not_stop_after_a_failed_start_leaves_play_stopping() {
    let mut play = Play::with([Game::refusing("exit"), Game::refusing("enter"), Game::default()]);

    let refusal = play.enter().unwrap_err();

    assert!(matches!(refusal, PlayError::Undecodable { .. }), "{refusal:?}");
    assert_eq!(play.session.play_session_state(), Stopping);
    assert_eq!(play.states(), [Stopping, Failed, Failed]);
    play.calls();

    play.change(0, |game| game.refuses.clear());
    play.session.exit_play_mode().unwrap();

    assert_eq!(play.calls(), ["0 exit", "1 dropped", "2 dropped"]);
    assert_eq!(play.session.play_session_state(), Stopped);
}

#[test]
fn pause_and_resume_reach_every_game_also_when_one_refuses() {
    let mut play = Play::running([Game::looping(), Game::looping()]);
    play.step().unwrap();
    assert_eq!(
        play.calls(),
        ["0 set_run_mode Running", "0 poll", "1 set_run_mode Running", "1 poll"]
    );
    play.change(0, |game| game.refuses = vec!["set_run_mode"]);

    let refusal = play.session.pause_play_mode().unwrap_err();

    assert_eq!(refusal.to_string(), "client: Pause failed: set_run_mode refused");
    assert_eq!(play.calls(), ["0 set_run_mode Paused", "1 set_run_mode Paused"]);
    assert_eq!(play.session.play_session_state(), Paused);
    assert_eq!(play.states(), [Paused, Paused]);

    play.change(0, |game| game.refuses.clear());
    play.change(1, |game| game.refuses = vec!["set_run_mode"]);
    play.step().map_err(|error| error.to_string()).unwrap();
    play.calls();

    let refusal = play.session.resume_play_mode().unwrap_err();

    assert_eq!(refusal.to_string(), "server: Resume failed: set_run_mode refused");
    assert_eq!(play.calls(), ["0 set_run_mode Running", "1 set_run_mode Running"]);
    assert_eq!(play.states(), [Playing, Playing]);
}

#[test]
fn one_game_alone_fails_without_its_name() {
    let mut play = Play::running([Game::looping()]);
    play.step().unwrap();
    play.change(0, |game| game.refuses = vec!["set_run_mode"]);

    let refusal = play.session.pause_play_mode().unwrap_err();

    assert!(matches!(refusal, SessionPlayError::PauseFailed(_)), "{refusal:?}");
}

#[test]
fn a_step_reaches_every_game_and_the_console_hears_all_of_them() {
    let mut play = Play::running([Game::default(), Game::looping()]);
    play.change(0, |game| game.logs = vec![PlayLog::info("from the client")]);
    play.change(1, |game| game.logs = vec![PlayLog::info("from the server")]);

    play.session.step_play_mode(3).unwrap();

    assert_eq!(play.calls(), ["0 step 3", "1 set_run_mode Running", "1 poll"]);
    let frames: Vec<u64> = play.session.play_instances().iter().map(|game| game.frame).collect();
    assert_eq!(frames, [3, 1]);
    assert_eq!(play.session.play_status().frame, 3);
    assert_eq!(said(&play, "from the client"), 1);
    assert_eq!(said(&play, "from the server"), 1);

    play.session.focus_play_instance(1).unwrap();
    assert_eq!(play.session.play_status().frame, 1);
}

#[test]
fn play_has_a_loop_of_its_own_when_any_game_has_one() {
    assert!(
        Play::running([Game::default(), Game::looping()])
            .session
            .play_has_own_loop()
    );
    assert!(
        !Play::running([Game::default(), Game::default()])
            .session
            .play_has_own_loop()
    );
}

#[test]
fn a_game_that_does_not_exit_keeps_none_of_the_others_running() {
    let mut play = Play::running([Game::default(), Game::refusing("exit"), Game::default()]);

    assert_eq!(blamed(play.session.exit_play_mode().map(|_| ())), ["server"]);

    assert_eq!(play.calls(), ["0 exit", "1 exit", "2 exit"]);
    assert_eq!(play.session.play_session_state(), Stopping);
    assert_eq!(play.states(), [Stopped, Stopping, Stopped]);
    assert!(play.session.play_backend_active());

    play.change(1, |game| game.refuses.clear());
    play.session.exit_play_mode().unwrap();

    assert_eq!(play.calls(), ["1 exit", "1 dropped", "2 dropped"]);
    assert_eq!(play.session.play_session_state(), Stopped);
}

#[test]
fn a_script_reload_reaches_every_game_with_scripts() {
    let mut play = Play::running([
        Game::scripted(ScriptReloadMode::Patch),
        Game::default(),
        Game::scripted(ScriptReloadMode::Full),
    ]);

    let reload = play.session.reload_active_play_scripts().unwrap();

    assert_eq!(play.calls(), ["0 reload_scripts", "2 reload_scripts"]);
    assert_eq!(reload.mode, ScriptReloadMode::Full);
    assert_eq!(reload.message, "client: reloaded; bot: reloaded");

    play.change(2, |game| game.scripts = Some(ScriptReloadMode::Patch));
    let reload = play.session.reload_active_play_scripts().unwrap();
    assert_eq!(reload.mode, ScriptReloadMode::Patch);
    play.calls();

    play.change(0, |game| game.refuses = vec!["reload_scripts"]);
    assert_eq!(
        blamed(play.session.reload_active_play_scripts().map(|_| ())),
        ["client"]
    );
    assert_eq!(play.calls(), ["0 reload_scripts", "2 reload_scripts"]);
}

#[test]
fn a_script_reload_names_no_game_when_one_alone_has_scripts() {
    let mut play = Play::running([Game::default(), Game::scripted(ScriptReloadMode::Patch)]);
    assert!(play.session.play_status().scripts_loaded);

    assert_eq!(play.session.reload_active_play_scripts().unwrap().message, "reloaded");

    play.change(1, |game| game.scripts = None);
    assert!(!play.session.play_status().scripts_loaded);
    let refusal = play.session.reload_active_play_scripts().unwrap_err();
    assert!(matches!(refusal, SessionPlayError::NoLoadedScripts), "{refusal:?}");
}

#[test]
fn new_imports_reach_every_game_also_when_one_refuses() {
    let mut play = Play::running([Game::refusing("refresh_imports"), Game::default()]);

    assert_eq!(blamed(play.session.refresh_play_imports().map(|_| ())), ["client"]);

    assert_eq!(play.calls(), ["0 refresh_imports", "1 refresh_imports"]);
}

#[test]
fn key_labels_reach_every_game_once() {
    let mut play = Play::running([Game::refusing("send_input"), Game::default()]);
    let labels = vec![("KeyQ".to_owned(), "A".to_owned())];

    assert_eq!(blamed(play.session.set_play_key_labels(labels.clone())), ["client"]);
    let sent = r#"send_input KeyLabels([("KeyQ", "A")])"#;
    assert_eq!(play.calls(), [format!("0 {sent}"), format!("1 {sent}")]);

    play.change(0, |game| game.refuses.clear());
    play.session.set_play_key_labels(labels).unwrap();
    assert_eq!(play.calls(), [format!("0 {sent}")]);

    play.session
        .set_play_key_labels(vec![("KeyQ".to_owned(), "Q".to_owned())])
        .unwrap();
    assert_eq!(play.calls_to("send_input").len(), 2);
}

#[test]
fn an_error_in_the_console_pauses_every_game() {
    let mut play = Play::running([Game::looping(), Game::looping()]);
    play.session.set_console_error_pause_enabled(true);
    play.change(1, |game| game.logs = vec![PlayLog::error("the server is lost")]);

    play.step().unwrap();

    assert_eq!(play.session.play_session_state(), Paused);
    assert_eq!(play.states(), [Paused, Paused]);
    assert_eq!(
        play.calls_to("set_run_mode"),
        [
            "0 set_run_mode Running",
            "1 set_run_mode Running",
            "0 set_run_mode Paused",
            "1 set_run_mode Paused",
        ]
    );
}

#[test]
fn input_and_edits_reach_the_focused_game_alone() {
    let mut play = Play::running([Game::default(), Game::default()]);
    play.session.focus_play_instance(1).unwrap();
    play.calls();
    let session = &mut play.session;

    session.send_play_text("hi").unwrap();
    session.send_play_scroll([0.0, 1.0]).unwrap();
    session.send_play_mouse_motion([1.0, 0.0]).unwrap();
    session.free_play_cursor().unwrap();
    session.send_play_command("Board", "move", "e4").unwrap();
    assert!(
        session
            .apply_live_node_edit(&authored_node().to_string(), &LiveNodeEdit::Name)
            .unwrap()
    );
    session.duplicate_play_nodes(&[&running_node(1).to_string()]);
    session.delete_play_nodes(&[&running_node(1).to_string()]);

    assert_eq!(
        play.calls(),
        [
            r#"1 send_input Text("hi")"#,
            "1 send_input Scroll { x: 0.0, y: 1.0 }",
            "1 send_input MouseMotion { x: 1.0, y: 0.0 }",
            "1 send_input FreeCursor",
            "1 send_command Board.move=e4",
            "1 apply_node Lamp",
            "1 duplicate_nodes",
            "1 snapshot_since",
            "1 delete_nodes",
            "1 snapshot_since",
        ]
    );
}

#[test]
fn a_rename_reaches_the_focused_game_alone() {
    let mut play = Play::running([Game::default(), Game::default()]);
    play.session.focus_play_instance(1).unwrap();
    play.calls();

    let authored = play.session.rename_node(&authored_node().to_string(), "Lantern");
    assert!(authored.is_success(), "{authored:?}");
    assert_eq!(play.calls(), ["1 apply_node Lantern"]);

    let running = play.session.rename_node(&running_node(1).to_string(), "Renamed");
    assert!(running.is_success(), "{running:?}");
    assert_eq!(play.calls(), ["1 snapshot_since", "1 apply_node Renamed"]);
}

#[test]
fn what_the_game_view_and_the_panels_read_comes_from_the_focused_game() {
    let locked = PlayCursor {
        visible: false,
        ..PlayCursor::FREE
    };
    let writing = PlayTextInput {
        enabled: true,
        ..PlayTextInput::default()
    };
    let mut play = Play::running([
        Game::default(),
        Game {
            cursor: locked,
            text_input: writing,
            ..Game::default()
        },
    ]);
    play.step().unwrap();
    assert_eq!(play.session.play_cursor(), Some(PlayCursor::FREE));
    assert_eq!(play.session.play_text_input(), Some(PlayTextInput::default()));
    assert_eq!(play.session.play_camera_status(), Some("the client's camera"));

    play.session.focus_play_instance(1).unwrap();
    play.calls();

    assert_eq!(play.session.play_cursor(), Some(locked));
    assert_eq!(play.session.play_text_input(), Some(writing));
    assert_eq!(play.session.play_camera_status(), Some("the server's camera"));
    assert_eq!(play.session.play_input_state().unwrap().keyboard_text, "server");
    assert_eq!(play.session.play_snapshot().unwrap().nodes[0].id, running_node(1));
    assert_eq!(play.session.play_frame().unwrap().live[0].id, running_node(1));
    assert_eq!(play.calls(), ["1 input_state", "1 snapshot", "1 snapshot_since"]);
}

#[test]
fn a_frame_and_a_navmesh_come_from_the_focused_game() {
    let mut play = Play::running([Game::presenting(), Game::presenting()]);
    play.session.focus_play_instance(1).unwrap();
    play.calls();

    let output = std::path::Path::new("/tmp/play-instances-frame.png");
    play.session.render_play_frame(output, 4, 4).unwrap();
    play.session
        .bake_nav_mesh(&[], &[], &NavBakeParams::default())
        .unwrap_err();

    assert_eq!(play.calls(), ["1 render_frame", "1 bake_nav_mesh"]);
}

#[test]
fn an_inspection_asks_the_focused_game() {
    let mut play = Play::running([Game::default(), Game::default()]);
    assert_eq!(play.session.play_inspection_session(), play.inspection_session(0));

    play.session.focus_play_instance(1).unwrap();
    play.calls();

    let session = play.session.play_inspection_session();
    assert!(session.is_some());
    assert_eq!(session, play.inspection_session(1));
    let request = InspectionRequest {
        session: session.unwrap(),
        domain: "fixture".to_owned(),
        query: Vec::new(),
    };
    let unsupported = Err(InspectionUnavailable::Unsupported);
    assert_eq!(play.session.inspect_play(request.clone()), unsupported);
    assert_eq!(play.session.command_play(request), unsupported);
    assert_eq!(play.calls(), ["1 inspect", "1 inspection_command"]);
}

#[test]
fn a_game_without_the_focus_is_polled_without_its_world() {
    let mut play = Play::running([Game::looping(), Game::looping()]);
    play.session.set_play_world_view(Some(PlayWorldView::default()));

    play.step().unwrap();

    assert_eq!(play.calls_to("poll"), ["0 poll with the world", "1 poll"]);
    let client = play.session.play_live_frame().unwrap();
    assert_eq!(client.live[0].id, running_node(0));

    play.session.focus_play_instance(1).unwrap();
    assert!(play.session.play_live_frame().is_none());
    play.step().unwrap();

    assert_eq!(play.calls_to("poll"), ["0 poll", "1 poll with the world"]);
    let server = play.session.play_live_frame().unwrap();
    assert_eq!(server.live[0].id, running_node(1));
    assert!(
        server.generation > client.generation,
        "a view that drew the client's world draws the server's"
    );

    play.session.focus_play_instance(0).unwrap();
    assert!(play.session.play_live_frame().unwrap().generation > server.generation);
}

#[test]
fn the_input_panel_follows_the_focus() {
    let mut play = Play::running([Game::default(), Game::default()]);
    play.session.set_play_input_view(true);
    play.session.set_play_input_trace_paused(true);
    assert!(play.session.sync_play_input());
    assert_eq!(play.session.play_input_snapshot().keyboard_text, "client");

    play.session.focus_play_instance(1).unwrap();

    assert!(play.session.play_input_trace_paused());
    assert!(play.session.sync_play_input());
    assert_eq!(play.session.play_input_snapshot().keyboard_text, "server");
    assert_eq!(play.calls_to("input_state"), ["0 input_state", "1 input_state"]);

    play.session.set_play_input_view(false);
    play.session.focus_play_instance(0).unwrap();
    assert!(!play.session.sync_play_input());
}

#[test]
fn a_node_selected_in_one_game_is_not_selected_in_the_next() {
    let mut play = Play::running([Game::default(), Game::default()]);
    play.session.set_play_world_view(Some(PlayWorldView::default()));
    play.step().unwrap();
    let selected = running_node(0).to_string();
    play.session.select_node(&selected);
    assert_eq!(play.session.selected_node_ids(), [selected]);

    play.session.focus_play_instance(1).unwrap();

    assert!(play.session.selected_node_ids().is_empty());
}

#[test]
fn the_focus_starts_at_the_first_game_that_shows_frames() {
    let play = Play::running([Game::default(), Game::presenting(), Game::presenting()]);
    assert_eq!(play.session.focused_play_instance(), Some(1));
    assert_eq!(play.session.play_frame_size(), Some((1280, 720)));
    assert!(play.session.play_frames().is_some());

    let play = Play::running([Game::default(), Game::default()]);
    assert_eq!(play.session.focused_play_instance(), Some(0));
    assert_eq!(play.session.play_frame_size(), None);
}

#[test]
fn the_game_views_size_reaches_the_games_that_show_frames() {
    let mut play = Play::running([Game::default(), Game::presenting(), Game::presenting()]);

    play.session.set_play_viewport(viewport(640, 480)).unwrap();

    assert_eq!(
        play.calls(),
        [
            "1 set_viewport 640x480 focused",
            "1 set_present 640x480",
            "2 set_viewport 640x480",
            "2 set_present 640x480",
        ]
    );
    play.session.set_play_viewport(viewport(640, 480)).unwrap();
    assert!(play.calls().is_empty(), "an unchanged size is not sent again");

    let unfocused = PlayViewport {
        focused: false,
        ..viewport(640, 480)
    };
    play.session.set_play_viewport(unfocused).unwrap();
    assert_eq!(play.calls(), ["1 set_viewport 640x480"]);
}

#[test]
fn the_focused_game_hears_of_the_game_view_also_when_it_shows_no_frames() {
    let mut play = Play::running([Game::default(), Game::default()]);
    play.session.set_play_viewport(viewport(640, 480)).unwrap();
    assert_eq!(play.calls(), ["0 set_viewport 640x480 focused"]);

    play.session.focus_play_instance(1).unwrap();

    assert_eq!(
        play.calls(),
        ["0 set_viewport 640x480", "1 set_viewport 640x480 focused"],
        "the game before it hears that it lost the focus"
    );
}

#[test]
fn a_size_one_game_refuses_reaches_the_others() {
    let mut play = Play::running([
        Game {
            refuses: vec!["set_viewport"],
            ..Game::presenting()
        },
        Game::presenting(),
    ]);

    assert_eq!(blamed(play.session.set_play_viewport(viewport(640, 480))), ["client"]);

    assert_eq!(
        play.calls_to("set_viewport"),
        ["0 set_viewport 640x480 focused", "1 set_viewport 640x480"]
    );
}

#[test]
fn a_focus_change_releases_what_the_game_before_it_held() {
    let mut play = Play::running([Game::default(), Game::default()]);
    let session = &mut play.session;
    session.send_play_input(&["Space".to_owned()]).unwrap();
    session.send_play_pointer(3.0, 4.0, &["Left".to_owned()]).unwrap();
    session
        .send_play_gamepad(0, "South", PlayGamepadValue::Button(true))
        .unwrap();
    session
        .send_play_gamepad(1, "LeftStickX", PlayGamepadValue::Axis(0.5))
        .unwrap();
    play.calls();

    play.session.focus_play_instance(1).unwrap();

    assert_eq!(
        play.calls_to("send_input"),
        [
            "0 send_input Keys([])",
            "0 send_input Pointer { x: 3.0, y: 4.0, buttons: [] }",
            r#"0 send_input Gamepad { pad: 0, control: "South", value: Button(false) }"#,
            r#"0 send_input Gamepad { pad: 1, control: "LeftStickX", value: Axis(0.0) }"#,
        ]
    );

    play.session.focus_play_instance(0).unwrap();
    play.session.focus_play_instance(1).unwrap();
    assert!(play.calls_to("send_input").is_empty(), "each is released once");
}

#[test]
fn a_key_held_with_its_text_is_released_with_the_focus() {
    let mut play = Play::running([Game::default(), Game::default()]);
    play.session.send_play_key_text("KeyA", "a").unwrap();
    play.calls();

    play.session.focus_play_instance(1).unwrap();

    assert_eq!(play.calls_to("send_input"), ["0 send_input Keys([])"]);
}

#[test]
fn a_focus_change_releases_nothing_the_player_let_go_of() {
    let mut play = Play::running([Game::default(), Game::default()]);
    let session = &mut play.session;
    session.send_play_input(&["Space".to_owned()]).unwrap();
    session.send_play_input(&[]).unwrap();
    session.send_play_pointer(3.0, 4.0, &["Left".to_owned()]).unwrap();
    session.send_play_pointer(5.0, 6.0, &[]).unwrap();
    for value in [PlayGamepadValue::Button(true), PlayGamepadValue::Button(false)] {
        session.send_play_gamepad(0, "South", value).unwrap();
    }
    for value in [PlayGamepadValue::Axis(0.5), PlayGamepadValue::Axis(0.0)] {
        session.send_play_gamepad(0, "LeftStickX", value).unwrap();
    }
    session.send_play_text("typed").unwrap();
    play.calls();

    play.session.focus_play_instance(1).unwrap();

    assert!(play.calls_to("send_input").is_empty());
}

#[test]
fn a_game_that_starts_over_holds_nothing_of_the_play_before() {
    let mut play = Play::running([Game::default(), Game::default()]);
    play.session.send_play_input(&["Space".to_owned()]).unwrap();
    play.session.exit_play_mode().unwrap();
    play.enter().unwrap();
    play.calls();

    play.session.focus_play_instance(1).unwrap();

    assert!(play.calls_to("send_input").is_empty());
}

#[test]
fn the_focus_moves_also_when_the_game_before_it_does_not_let_go() {
    let mut play = Play::running([Game::default(), Game::default()]);
    play.session.send_play_input(&["Space".to_owned()]).unwrap();
    play.session.send_play_pointer(3.0, 4.0, &["Left".to_owned()]).unwrap();
    play.calls();
    play.change(0, |game| game.refuses = vec!["send_input"]);

    assert_eq!(blamed(play.session.focus_play_instance(1)), ["client"]);

    assert_eq!(play.session.focused_play_instance(), Some(1));
    assert_eq!(play.calls_to("send_input").len(), 2, "the pointer is released too");
}

#[test]
fn only_a_running_game_takes_the_focus() {
    let mut play = Play::running([Game::default(), Game::default()]);
    play.session.focus_play_instance(0).unwrap();
    assert!(play.calls().is_empty(), "the game that has the focus keeps it");

    for index in [2, 7] {
        let refusal = play.session.focus_play_instance(index).unwrap_err();
        assert!(
            matches!(refusal, SessionPlayError::NoRunningInstance(named) if named == index),
            "{refusal:?}"
        );
    }

    play.end(1, End::Crashed).unwrap_err();
    let refusal = play.session.focus_play_instance(1).unwrap_err();
    assert_eq!(refusal.to_string(), "Play has no running game at index 1.");
    assert_eq!(play.session.focused_play_instance(), Some(0));

    play.session.exit_play_mode().unwrap();
    play.session.focus_play_instance(0).unwrap_err();
}

#[test]
fn a_paused_game_takes_the_focus() {
    let mut play = Play::running([Game::default(), Game::default()]);
    play.session.pause_play_mode().unwrap();

    play.session.focus_play_instance(1).unwrap();

    assert_eq!(play.session.focused_play_instance(), Some(1));
    assert_eq!(play.states(), [Paused, Paused]);
}

#[test]
fn a_paused_game_that_takes_the_focus_draws_a_frame_to_show() {
    let mut play = Play::running([Game::presenting(), Game::presenting(), Game::default()]);
    play.session.set_play_viewport(viewport(640, 480)).unwrap();
    play.calls();
    play.session.focus_play_instance(1).unwrap();
    assert!(
        play.calls_to("set_present").is_empty(),
        "a running game draws its next frame"
    );

    play.session.pause_play_mode().unwrap();
    let ring = |play: &Play| play.session.play_frames().map(FrameRing::generation);
    play.session.focus_play_instance(0).unwrap();
    let first = ring(&play);
    assert_eq!(play.calls_to("set_present"), ["0 set_present 640x480"]);

    play.session.focus_play_instance(2).unwrap();
    assert!(play.calls_to("set_present").is_empty(), "it shows no frames");
    play.session.focus_play_instance(0).unwrap();
    assert_eq!(play.calls_to("set_present"), ["0 set_present 640x480"]);
    assert!(ring(&play) > first, "the frame comes in a ring of its own");
}

#[test]
fn failed_loads_come_from_every_game_and_outlive_play() {
    let mut play = Play::running([Game::default(), Game::default()]);
    for index in 0..2 {
        play.change(index, |game| game.failed_loads = vec![failed_load(index)]);
    }
    play.step().unwrap();
    let both = [failed_load(0).asset_id, failed_load(1).asset_id];
    assert_eq!(handed_over(&mut play), both);
    assert!(handed_over(&mut play).is_empty());

    for index in 0..2 {
        play.change(index, |game| game.failed_loads = vec![failed_load(index)]);
    }
    play.step().unwrap();
    play.session.exit_play_mode().unwrap();
    assert_eq!(handed_over(&mut play), both);
}

#[test]
fn play_goes_on_without_a_game_that_is_not_essential() {
    let mut play = Play::running([Game::default(), Game::default(), Game::default()]);
    play.step().unwrap();

    let failure = play.end(1, End::Crashed).unwrap_err();

    assert_eq!(failure.to_string(), "server: Play failed: server ended");
    assert_eq!(play.session.play_session_state(), Playing);
    let ended = status("server", Failed, 1);
    assert_eq!(play.session.play_instances()[1], ended);
    assert_eq!(play.states(), [Playing, Failed, Playing]);
    assert_eq!(play.session.focused_play_instance(), Some(0));
    play.calls();

    play.step().unwrap();
    play.session.pause_play_mode().unwrap();
    assert_eq!(play.calls(), ["0 step 1", "2 step 1"]);
    assert_eq!(play.session.play_instances()[1], ended);

    play.session.exit_play_mode().unwrap();
    assert_eq!(play.calls(), ["0 exit", "2 exit", "1 dropped", "2 dropped"]);
}

#[test]
fn a_game_that_hung_is_stopped_with_play() {
    let mut play = Play::running([Game::default(), Game::default()]);

    play.end(1, End::Hung).unwrap_err();

    assert_eq!(play.states(), [Playing, Stopping]);
    assert_eq!(play.session.play_session_state(), Playing);
    play.calls();
    play.session.exit_play_mode().unwrap();
    assert_eq!(play.calls(), ["0 exit", "1 exit", "1 dropped"]);
    assert_eq!(play.session.play_session_state(), Stopped);
}

#[test]
fn the_focus_leaves_a_game_that_ended_for_one_that_shows_frames() {
    let mut play = Play::running([Game::default(), Game::presenting(), Game::presenting()]);
    play.session.set_play_viewport(viewport(640, 480)).unwrap();
    play.session.set_play_world_view(Some(PlayWorldView::default()));
    play.step().unwrap();
    let selected = running_node(1).to_string();
    play.session.select_node(&selected);
    play.calls();

    play.end(1, End::Crashed).unwrap_err();

    assert_eq!(play.session.focused_play_instance(), Some(2));
    assert_eq!(play.calls_to("set_viewport"), ["2 set_viewport 640x480 focused"]);
    assert!(play.session.selected_node_ids().is_empty());
    play.step().unwrap();
    assert_eq!(play.calls(), ["0 step 1", "2 step 1", "2 snapshot_since"]);

    play.end(2, End::Crashed).unwrap_err();
    assert_eq!(play.session.focused_play_instance(), Some(0));
    assert_eq!(play.session.play_session_state(), Playing);
}

#[test]
fn the_end_of_an_essential_game_ends_play() {
    let mut play = Play::running([Game::default(), Game::default(), Game::default()]);
    play.session.focus_play_instance(1).unwrap();
    play.session.set_play_input_view(true);
    play.calls();

    assert_eq!(blamed(play.end(0, End::Crashed)), ["client"]);

    assert_eq!(
        play.calls(),
        [
            "0 step 1",
            "1 step 1",
            "2 step 1",
            "1 exit",
            "2 exit",
            "1 dropped",
            "2 dropped",
        ]
    );
    assert_eq!(play.session.play_session_state(), Failed);
    assert!(!play.session.play_backend_active());
    assert_eq!(play.session.play_instances(), []);

    play.enter().unwrap();
    assert_eq!(play.session.focused_play_instance(), Some(0));
    assert!(play.session.sync_play_input(), "the panel shows the first game again");
}

#[test]
fn play_waits_to_be_stopped_when_an_essential_game_hung() {
    let mut play = Play::running([Game::default(), Game::default()]);

    assert_eq!(blamed(play.end(0, End::Hung)), ["client"]);

    assert_eq!(play.session.play_session_state(), Stopping);
    assert_eq!(play.states(), [Stopping, Stopped]);
    assert!(matches!(play.step(), Err(SessionPlayError::CannotStep)));
    play.calls();
    play.session.exit_play_mode().unwrap();
    assert_eq!(play.calls(), ["0 exit", "1 dropped"]);
    assert_eq!(play.session.play_session_state(), Stopped);
}

#[test]
fn a_game_that_does_not_exit_with_play_is_named_beside_the_one_that_ended_it() {
    let mut play = Play::running([Game::default(), Game::refusing("exit")]);

    assert_eq!(blamed(play.end(0, End::Crashed)), ["client", "server"]);

    assert_eq!(play.session.play_session_state(), Stopping);
    assert_eq!(play.states(), [Failed, Stopping]);
}

#[test]
fn play_ends_with_its_last_game_also_when_none_is_essential() {
    let mut play = Play::with([Game::default(), Game::default()]);
    play.enter_with(&[]).unwrap();

    play.end(0, End::Crashed).unwrap_err();
    assert_eq!(play.session.play_session_state(), Playing);
    assert_eq!(play.session.focused_play_instance(), Some(1));

    play.end(1, End::Crashed).unwrap_err();
    assert_eq!(play.session.play_session_state(), Failed);
    assert_eq!(play.session.play_instances(), []);
}

/// Every size a texture was made at for a game's ring.
#[derive(Debug, Default)]
struct Exporter(Arc<Mutex<Vec<(u32, u32)>>>);

impl FrameSlotExporter for Exporter {
    fn export(&self, descriptor: FrameDescriptor) -> Result<Vec<SharedTextureMemory>, FrameSlotExportError> {
        self.0.lock().unwrap().push((descriptor.width(), descriptor.height()));
        Ok(Vec::new())
    }
}

#[test]
fn no_game_is_offered_textures_after_one_could_not_use_them() {
    let mut play = Play::with([
        Game::presenting(),
        Game {
            refuses: vec!["share_frame_slots"],
            ..Game::presenting()
        },
        Game::presenting(),
    ]);
    let exports = Arc::default();
    play.session
        .set_play_frame_exporter(Arc::new(Exporter(Arc::clone(&exports))));

    play.enter().unwrap();

    assert_eq!(
        play.calls_to("share_frame_slots"),
        ["0 share_frame_slots", "1 share_frame_slots"]
    );
    assert_eq!(said(&play, "through memory"), 1);
    assert_eq!(exports.lock().unwrap().len(), 2);

    play.session.set_play_viewport(viewport(640, 480)).unwrap();
    assert!(play.calls_to("share_frame_slots").is_empty());
}

#[test]
fn a_size_a_game_cannot_take_in_textures_turns_them_off_for_all() {
    let mut play = Play::with([Game::presenting(), Game::presenting()]);
    play.session.set_play_frame_exporter(Arc::new(Exporter::default()));
    play.enter().unwrap();
    play.calls();
    play.change(0, |game| game.refuses = vec!["share_frame_slots"]);

    play.session.set_play_viewport(viewport(640, 480)).unwrap();

    assert_eq!(play.calls_to("share_frame_slots"), ["0 share_frame_slots"]);
}

#[test]
fn a_game_starts_in_the_world_it_was_given() {
    let mut play = Play::running([Game::default(), Game::default()]);

    for index in 0..2 {
        play.session.focus_play_instance(index).unwrap();
        assert_eq!(play.session.play_snapshot().unwrap().nodes[0].id, running_node(index));
    }
}
