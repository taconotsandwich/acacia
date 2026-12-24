//! What a Play step leaves in the published snapshot.

use std::sync::{Arc, Mutex};

use acacia_node::{NodeData, NodeFile};

use crate::play::{
    LiveNodeEdit, PlayError, PlayLog, PlayModeBackend, PlaySessionStart, PlaySessionState, PlayStepResult, PlayViewport,
};
use crate::state::SnapshotHandle;

use super::EditorSession;

/// What the next step of a [`ToldBackend`] does.
#[derive(Debug, Default)]
struct NextStep {
    logs: Vec<PlayLog>,
    fails: bool,
    advances: bool,
}

/// A backend whose next step does what the test told it to. A step told
/// nothing leaves the game on the frame it had reached.
#[derive(Debug, Default)]
struct ToldBackend {
    active: bool,
    world: Option<NodeFile>,
    frame: u64,
    next: Arc<Mutex<NextStep>>,
}

impl PlayModeBackend for ToldBackend {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        self.active = true;
        self.world = Some(start.world.clone());
        Ok(PlayStepResult::default())
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        let next = std::mem::take(&mut *self.next.lock().unwrap());
        if next.fails {
            return Err(PlayError::backend("the game stopped answering"));
        }
        if next.advances {
            self.frame += u64::from(frames);
        }
        Ok(PlayStepResult {
            frame: self.frame,
            logs: next.logs,
            ..PlayStepResult::default()
        })
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.active = false;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.world.clone().ok_or(PlayError::NotActive)
    }

    fn is_active(&self) -> bool {
        self.active
    }

    fn scripts_loaded(&self) -> bool {
        false
    }

    fn apply_node(&mut self, _node: &NodeData, _edit: &LiveNodeEdit) -> Result<(), PlayError> {
        Ok(())
    }
}

/// A session in Play on a [`ToldBackend`] that reads `next`.
fn playing(next: &Arc<Mutex<NextStep>>) -> EditorSession {
    let mut session = crate::test_play_backend::session(ToldBackend {
        next: Arc::clone(next),
        ..ToldBackend::default()
    });
    session.enter_play_mode().unwrap();
    assert_eq!(session.play_session_state(), PlaySessionState::Playing);
    session
}

/// The frame each game of the published snapshot reached.
fn published_frames(published: &SnapshotHandle) -> Vec<u64> {
    let snapshot = published.read().snapshot;
    snapshot.play_instances.iter().map(|game| game.frame).collect()
}

#[test]
fn a_step_publishes_the_frame_the_game_reached() {
    let next = Arc::default();
    let mut session = playing(&next);
    let published = session.snapshot_handle();
    assert_eq!(published_frames(&published), [0]);
    next.lock().unwrap().advances = true;

    session.step_play_mode(3).unwrap();

    assert_eq!(published_frames(&published), [3]);
}

#[test]
fn a_step_publishes_what_the_game_logged() {
    let next = Arc::default();
    let mut session = playing(&next);
    let published = session.snapshot_handle();
    next.lock().unwrap().logs = vec![PlayLog::info("the lamp is lit")];

    session.step_play_mode(1).unwrap();

    let snapshot = published.read().snapshot;
    assert!(
        snapshot
            .console_entries
            .iter()
            .any(|entry| entry.message == "the lamp is lit")
    );
}

#[test]
fn a_step_that_fails_publishes_the_state_it_left_play_in() {
    let next = Arc::default();
    let mut session = playing(&next);
    let published = session.snapshot_handle();
    assert_eq!(published.read().snapshot.play_session_state, PlaySessionState::Playing);
    next.lock().unwrap().fails = true;

    assert!(session.step_play_mode(1).is_err());

    let state = session.play_session_state();
    assert_ne!(state, PlaySessionState::Playing);
    assert_eq!(published.read().snapshot.play_session_state, state);
}

#[test]
fn a_step_publishes_an_error_log_that_pauses_play() {
    let next = Arc::default();
    let mut session = playing(&next);
    session.set_console_error_pause_enabled(true);
    let published = session.snapshot_handle();
    next.lock().unwrap().logs = vec![PlayLog::error("the lamp broke")];

    session.step_play_mode(1).unwrap();

    let snapshot = published.read().snapshot;
    assert_eq!(snapshot.play_session_state, PlaySessionState::Paused);
    assert!(
        snapshot
            .console_entries
            .iter()
            .any(|entry| entry.message == "the lamp broke")
    );
}

#[test]
fn a_step_that_changes_nothing_the_panels_show_publishes_nothing() {
    let next = Arc::default();
    let mut session = playing(&next);
    let published = session.snapshot_handle();
    session.step_play_mode(1).unwrap();
    let version = published.version();
    let builds = EditorSession::snapshot_builds();

    session.step_play_mode(1).unwrap();
    session.step_play_mode(1).unwrap();

    assert_eq!(
        published.version(),
        version,
        "an idle step left the published snapshot as it was"
    );
    assert_eq!(
        EditorSession::snapshot_builds(),
        builds + 2,
        "each step builds the one snapshot it compares"
    );
}

#[test]
fn a_step_that_advanced_the_game_builds_the_snapshot_it_publishes_once() {
    let next = Arc::default();
    let mut session = playing(&next);
    let published = session.snapshot_handle();
    session.step_play_mode(1).unwrap();
    let version = published.version();
    let builds = EditorSession::snapshot_builds();
    next.lock().unwrap().advances = true;

    session.step_play_mode(1).unwrap();

    assert_eq!(published.version(), version + 1);
    assert_eq!(EditorSession::snapshot_builds(), builds + 1);
}
