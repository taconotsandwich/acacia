//! A game without a window: it hears nothing of the Game View, and the Game
//! View shows nothing of it.

use super::*;

#[test]
fn a_headless_game_is_told_nothing_of_the_game_view() {
    let labels = |label: &str| vec![("KeyQ".to_owned(), label.to_owned())];
    let mut play = Play::with([
        Game::presenting(),
        Game {
            headless: true,
            scripts: Some(ScriptReloadMode::Full),
            ..Game::presenting()
        },
    ]);
    play.session.set_play_frame_exporter(Arc::new(Exporter::default()));
    play.session.set_play_viewport(viewport(640, 480)).unwrap();
    play.session.set_play_key_labels(labels("A")).unwrap();
    play.calls();
    let told_the_server = |play: &Play| {
        let mut calls = play.calls();
        calls.retain(|call| call.starts_with('1'));
        calls
    };

    play.enter().unwrap();
    assert_eq!(
        told_the_server(&play),
        ["1 enter instance.name=server instance.view=headless headless"]
    );
    assert_eq!(play.session.focused_play_instance(), Some(0));

    play.session.set_play_viewport(viewport(320, 240)).unwrap();
    play.session.set_play_key_labels(labels("Q")).unwrap();
    assert!(told_the_server(&play).is_empty());

    play.session.focus_play_instance(1).unwrap();
    play.session.set_play_viewport(viewport(800, 600)).unwrap();
    assert!(told_the_server(&play).is_empty(), "also while it has the focus");
    assert!(play.session.play_frames().is_none());
    assert_eq!(play.session.play_frame_size(), None);

    play.session.reload_active_play_scripts().unwrap();
    play.session.set_play_viewport(viewport(640, 480)).unwrap();
    play.step().unwrap();
    assert_eq!(told_the_server(&play), ["1 reload_scripts", "1 step 1"]);
}

#[test]
fn a_headless_game_is_not_the_one_the_game_view_starts_with() {
    let headless = || Game {
        headless: true,
        ..Game::presenting()
    };
    let play = Play::running([headless(), Game::presenting()]);
    assert_eq!(play.session.focused_play_instance(), Some(1));

    let play = Play::running([headless(), headless()]);
    assert_eq!(play.session.focused_play_instance(), Some(0));
    assert!(play.session.play_frames().is_none());
}

#[test]
fn a_headless_client_has_no_picture_and_bakes_a_navmesh() {
    let mut play = Play::running([Game {
        headless: true,
        ..Game::default()
    }]);
    play.step().unwrap();
    play.calls();

    assert_eq!(play.session.play_camera_status(), Some("This game has no picture."));
    let output = std::path::Path::new("/tmp/play-instances-headless-frame.png");
    let refusal = play.session.render_play_frame(output, 4, 4).unwrap_err();
    assert!(matches!(refusal, SessionPlayError::GameHasNoPicture), "{refusal:?}");
    play.session
        .bake_nav_mesh(&[], &[], &NavBakeParams::default())
        .unwrap_err();

    assert_eq!(play.calls(), ["0 bake_nav_mesh"]);
}

#[test]
fn the_backend_of_a_headless_game_hears_of_the_game_view_once_play_ended() {
    let mut play = Play::running([Game {
        headless: true,
        ..Game::default()
    }]);
    play.session.set_play_viewport(viewport(640, 480)).unwrap();
    assert!(play.calls().is_empty());

    play.session.exit_play_mode().unwrap();
    play.calls();
    play.session.set_play_viewport(viewport(640, 480)).unwrap();

    assert_eq!(play.calls(), ["0 set_viewport 640x480 focused"]);
}
