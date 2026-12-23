use super::{RenderCoordinatorError, capture_size};
use crate::test_support::arena_project::ArenaProject;
use acacia_editor::session::SessionPlayError;
use acacia_editor::test_play_backend::Backend;

#[test]
fn explicit_capture_size_drives_hidden_surface_fallback() {
    assert_eq!(capture_size(Some(640), Some(360), (1280, 720)), (640, 360));
    assert_eq!(capture_size(Some(0), Some(5000), (1280, 720)), (1, 4096));
    assert_eq!(capture_size(Some(640), None, (1280, 720)), (1280, 720));
}

#[test]
fn capture_presented_game_view_fails_without_active_play_session() {
    let render = super::super::RenderCoordinator::new(None, 0);
    let mut session = acacia_editor::session::EditorSession::new();
    assert!(render.capture_presented_game_view(&mut session, 4, 4).is_err());
}

/// What the Game View answers a capture of the one game of `plan`, whose
/// backend draws nothing.
fn captured(plan: &str) -> RenderCoordinatorError {
    let mut project = ArenaProject::playing_through(Backend::default());
    project.session.enter_play_plan(Some(plan)).unwrap();
    super::super::RenderCoordinator::new(None, 0)
        .capture_session_game_view(&mut project.session, Some(4), Some(4))
        .expect_err("the game draws no frame")
}

#[test]
fn a_capture_of_a_focused_server_says_that_it_has_no_picture() {
    let refused = captured("dedicated");
    assert!(
        matches!(
            refused,
            RenderCoordinatorError::PlaySession(SessionPlayError::GameHasNoPicture)
        ),
        "{refused:?}"
    );
    assert_eq!(refused.to_string(), "This game has no picture.");

    let missing = captured("arena");
    assert!(
        matches!(missing, RenderCoordinatorError::PlayDrawsNoFrames),
        "{missing:?}"
    );
}
