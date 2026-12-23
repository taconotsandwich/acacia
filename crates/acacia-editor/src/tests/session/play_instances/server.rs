//! A dedicated server among the games of Play: what it is told, what the
//! editor shows of it, and which backend serves the editor beside it.

use crate::play::PlayComposition;

use super::*;

const NO_PICTURE: &str = "This game has no picture.";

/// A server whose backend could draw frames, as every program of a game can.
fn server() -> Game {
    Game {
        role: RuntimeRole::Server,
        scripts: Some(ScriptReloadMode::Full),
        ..Game::presenting()
    }
}

/// What the editor asked of the game at `index`, among the calls since they
/// were last read.
fn told(play: &Play, index: usize) -> Vec<String> {
    let mut calls = play.calls();
    calls.retain(|call| call.starts_with(&index.to_string()));
    calls
}

fn labels(label: &str) -> Vec<(String, String)> {
    vec![("KeyQ".to_owned(), label.to_owned())]
}

#[test]
fn a_server_is_told_its_role_and_nothing_of_a_screen() {
    let mut play = Play::with([Game::presenting(), server()]);
    play.session.set_play_frame_exporter(Arc::new(Exporter::default()));
    play.session.set_play_viewport(viewport(640, 480)).unwrap();
    play.session.set_play_key_labels(labels("A")).unwrap();
    play.calls();

    play.enter().unwrap();
    let mut calls = play.calls();
    calls.retain(|call| call.starts_with('1') || call.contains("enter"));
    let entered_as_server = "1 enter instance.name=server instance.view=headless headless as server";
    assert_eq!(calls, [entered(0, ""), entered_as_server.to_owned()]);

    play.session.set_play_viewport(viewport(320, 240)).unwrap();
    play.session.set_play_key_labels(labels("Q")).unwrap();
    assert!(told(&play, 1).is_empty());

    play.session.focus_play_instance(1).unwrap();
    play.session.set_play_viewport(viewport(800, 600)).unwrap();
    play.session.set_play_key_labels(labels("W")).unwrap();
    assert!(told(&play, 1).is_empty(), "also while it has the focus");
    assert!(play.session.play_frames().is_none());
    assert_eq!(play.session.play_frame_size(), None);

    play.session.reload_active_play_scripts().unwrap();
    play.session.set_play_viewport(viewport(640, 480)).unwrap();
    play.step().unwrap();
    assert_eq!(told(&play, 1), ["1 reload_scripts", "1 step 1"]);
}

#[test]
fn a_server_takes_no_input() {
    let mut play = Play::running([server(), Game::default()]);
    play.session.focus_play_instance(0).unwrap();
    play.calls();
    let session = &mut play.session;

    let refusals = [
        session.send_play_input(&["Space".to_owned()]).map(drop),
        session.send_play_key_text("KeyA", "a"),
        session.send_play_text("hi").map(drop),
        session.send_play_pointer(3.0, 4.0, &["Left".to_owned()]).map(drop),
        session.send_play_scroll([0.0, 1.0]),
        session.send_play_mouse_motion([1.0, 0.0]),
        session.send_play_composition(PlayComposition::Started),
        session.send_play_gamepad(0, "South", PlayGamepadValue::Button(true)),
        session.free_play_cursor(),
    ];

    for refusal in refusals {
        assert_eq!(refusal.unwrap_err().to_string(), "A server takes no input.");
    }
    play.session.focus_play_instance(1).unwrap();
    assert!(told(&play, 0).is_empty(), "it held nothing that the focus releases");
    play.session.send_play_text("hi").unwrap();
    assert_eq!(play.calls_to("send_input"), [r#"1 send_input Text("hi")"#]);
}

#[test]
fn the_panels_show_the_world_of_a_focused_server_and_its_edits_go_there() {
    let mut play = Play::running([Game::default(), server()]);
    play.session.set_play_world_view(Some(PlayWorldView::default()));
    play.session.focus_play_instance(1).unwrap();
    play.step().unwrap();
    play.calls();

    assert_eq!(play.session.play_live_frame().unwrap().live[0].id, running_node(1));
    let session = &mut play.session;
    session.send_play_command("Board", "move", "e4").unwrap();
    let edited = session.apply_live_node_edit(&authored_node().to_string(), &LiveNodeEdit::Name);
    assert!(edited.unwrap());
    session.delete_play_nodes(&[&running_node(1).to_string()]);

    assert_eq!(
        play.calls(),
        [
            "1 send_command Board.move=e4",
            "1 apply_node Lamp",
            "1 delete_nodes",
            "1 snapshot_since",
        ]
    );
}

#[test]
fn a_focused_server_has_no_picture() {
    let mut play = Play::running([Game::default(), server()]);
    play.session.focus_play_instance(1).unwrap();
    play.step().unwrap();
    play.calls();

    assert_eq!(play.session.play_camera_status(), Some(NO_PICTURE));
    let output = std::path::Path::new("/tmp/play-instances-server-frame.png");
    let refusal = play.session.render_play_frame(output, 4, 4).unwrap_err();
    assert_eq!(refusal.to_string(), NO_PICTURE);
    assert!(play.calls().is_empty());

    play.session.focus_play_instance(0).unwrap();
    assert_eq!(play.session.play_camera_status(), Some("the client's camera"));
    play.session.render_play_frame(output, 4, 4).unwrap();
    assert_eq!(play.calls_to("render_frame"), ["0 render_frame"]);

    play.session.focus_play_instance(1).unwrap();
    play.session.exit_play_mode().unwrap();
    assert_eq!(play.session.play_camera_status(), None);
}

#[test]
fn a_backend_beside_a_focused_server_bakes_the_navmesh() {
    let mut play = Play::running([server(), Game::default()]);
    play.session.focus_play_instance(0).unwrap();
    play.add(Game::default());
    play.calls();
    let bake = |play: &mut Play| {
        let baked = play.session.bake_nav_mesh(&[], &[], &NavBakeParams::default());
        baked.unwrap_err().to_string()
    };

    assert_eq!(bake(&mut play), "Navmesh bake failed: nothing to bake");
    assert_eq!(play.calls(), ["2 bake_nav_mesh", "2 dropped"]);
    assert_eq!(play.states(), [Playing, Playing]);

    play.run_one_game_only();
    assert_eq!(
        bake(&mut play),
        "A server bakes no navmesh, and this play backend runs one game only."
    );
    assert!(play.calls().is_empty());
}

/// The first backend serves the editor while Play is stopped, however the
/// server in it ended.
#[test]
fn the_backend_of_a_server_serves_the_editor_once_play_ended() {
    let mut stopped = Play::running([server()]);
    stopped.session.exit_play_mode().unwrap();
    let mut crashed = Play::running([server()]);
    crashed.end(0, End::Crashed).unwrap_err();
    let mut refused = Play::with([Game {
        refuses: vec!["enter"],
        ..server()
    }]);
    refused.enter().unwrap_err();

    for mut play in [stopped, crashed, refused] {
        play.calls();
        play.session.set_play_viewport(viewport(640, 480)).unwrap();
        let output = std::path::Path::new("/tmp/play-instances-edited-frame.png");
        play.session.render_play_frame(output, 4, 4).unwrap();
        play.session
            .bake_nav_mesh(&[], &[], &NavBakeParams::default())
            .unwrap_err();

        assert_eq!(
            play.calls(),
            ["0 set_viewport 640x480 focused", "0 render_frame", "0 bake_nav_mesh"]
        );
    }
}
