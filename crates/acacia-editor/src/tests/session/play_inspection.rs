//! Inspecting the running session from the editor. The session may be behind a
//! pipe, so all the editor has is what the backend answers, and an answer from
//! the wrong session stops here.

use std::path::Path;
use std::sync::{Arc, Mutex};

use acacia_node::NodeFile;

use crate::play::{
    InspectionReply, InspectionRequest, InspectionSnapshot, InspectionUnavailable, PlayError,
    PlayModeBackend, PlaySessionId, PlayStepResult, PlayViewport,
};

use super::EditorSession;
use super::play::lamp_session;

#[derive(Debug, Default)]
struct Game {
    running: Option<PlaySessionId>,
    /// The session answers claim to be from, when not the running one.
    answers_as: Option<PlaySessionId>,
    /// What the running session says instead of answering.
    refuses_with: Option<InspectionUnavailable>,
    /// How many requests reached the backend.
    asked: usize,
}

type SharedGame = Arc<Mutex<Game>>;

#[derive(Debug)]
struct RunningGame(SharedGame);

impl PlayModeBackend for RunningGame {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(
        &mut self,
        _world: &NodeFile,
        _project_root: &Path,
    ) -> Result<PlayStepResult, PlayError> {
        self.0.lock().unwrap().running = Some(PlaySessionId::fresh());
        Ok(PlayStepResult::default())
    }

    fn step(&mut self, _frames: u32) -> Result<PlayStepResult, PlayError> {
        Ok(PlayStepResult::default())
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.0.lock().unwrap().running = None;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        Err(PlayError::NotActive)
    }

    fn is_active(&self) -> bool {
        self.0.lock().unwrap().running.is_some()
    }

    fn scripts_loaded(&self) -> bool {
        false
    }

    fn inspection_session(&self) -> Option<PlaySessionId> {
        self.0.lock().unwrap().running
    }

    fn inspect(&mut self, request: InspectionRequest) -> InspectionReply {
        let mut game = self.0.lock().unwrap();
        game.asked += 1;
        if let Some(reason) = game.refuses_with.clone() {
            return Err(reason);
        }
        Ok(InspectionSnapshot {
            session: game.answers_as.or(game.running).unwrap(),
            domain: request.domain,
            frame: 12,
            records: Vec::new(),
        })
    }
}

fn playing() -> (EditorSession, SharedGame, PlaySessionId) {
    let game = SharedGame::default();
    let mut session = lamp_session();
    session
        .install_play_backend(RunningGame(Arc::clone(&game)))
        .unwrap();
    assert!(session.enter_play_mode().unwrap().is_success());
    let running = session
        .play_inspection_session()
        .expect("Play must report its session");
    (session, game, running)
}

fn asking(session: PlaySessionId) -> InspectionRequest {
    InspectionRequest {
        session,
        domain: "fixture".to_owned(),
        query: Vec::new(),
    }
}

#[test]
fn a_snapshot_of_the_running_session_reaches_the_caller_paused_or_not() {
    let (mut session, _, running) = playing();
    let expected = InspectionSnapshot {
        session: running,
        domain: "fixture".to_owned(),
        frame: 12,
        records: Vec::new(),
    };

    assert_eq!(session.inspect_play(asking(running)), Ok(expected.clone()));

    assert!(session.pause_play_mode().unwrap().is_success());
    assert_eq!(session.play_inspection_session(), Some(running));
    assert_eq!(session.inspect_play(asking(running)), Ok(expected));
}

#[test]
fn a_snapshot_from_an_earlier_session_is_refused() {
    let (mut session, game, running) = playing();
    let earlier = PlaySessionId::fresh();
    game.lock().unwrap().answers_as = Some(earlier);

    assert_eq!(
        session.inspect_play(asking(running)),
        Err(InspectionUnavailable::StaleSession {
            requested: running,
            answered_by: earlier,
        })
    );
}

#[test]
fn a_session_that_cannot_answer_says_so_to_the_caller() {
    let (mut session, game, running) = playing();
    let ended = InspectionUnavailable::SessionEnded {
        detail: "the process exited".to_owned(),
    };
    game.lock().unwrap().refuses_with = Some(ended.clone());

    assert_eq!(session.inspect_play(asking(running)), Err(ended));
}

#[test]
fn outside_play_there_is_nothing_to_inspect_and_the_backend_is_not_asked() {
    let any_session = PlaySessionId::fresh();

    let mut session = lamp_session();
    assert_eq!(session.play_inspection_session(), None);
    assert_eq!(
        session.inspect_play(asking(any_session)),
        Err(InspectionUnavailable::NoSession)
    );

    let game = SharedGame::default();
    session
        .install_play_backend(RunningGame(Arc::clone(&game)))
        .unwrap();
    assert_eq!(session.play_inspection_session(), None);
    assert_eq!(
        session.inspect_play(asking(any_session)),
        Err(InspectionUnavailable::NoSession)
    );

    assert!(session.enter_play_mode().unwrap().is_success());
    let running = session.play_inspection_session().unwrap();
    session.exit_play_mode().unwrap();
    assert_eq!(session.play_inspection_session(), None);
    assert_eq!(
        session.inspect_play(asking(running)),
        Err(InspectionUnavailable::NoSession)
    );

    assert_eq!(game.lock().unwrap().asked, 0);
}
