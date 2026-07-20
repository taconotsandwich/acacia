use std::path::Path;

use acacia_node::NodeFile;

use crate::{
    play::{PlayError, PlayLog, PlayModeBackend, PlaySessionState, PlayStepResult},
    state::ConsoleEntry,
};

use super::EditorSession;

#[derive(Debug)]
struct LifecycleBackend {
    active: bool,
    world: Option<NodeFile>,
    enter_logs: Vec<PlayLog>,
}

impl LifecycleBackend {
    fn with_enter_error_log() -> Self {
        Self {
            active: false,
            world: None,
            enter_logs: vec![PlayLog::error("runtime error")],
        }
    }
}

impl PlayModeBackend for LifecycleBackend {
    fn set_viewport_size(&mut self, _width: u32, _height: u32) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(
        &mut self,
        world: &NodeFile,
        _project_root: &Path,
    ) -> Result<PlayStepResult, PlayError> {
        self.active = true;
        self.world = Some(world.clone());
        Ok(PlayStepResult {
            frame: 0,
            logs: std::mem::take(&mut self.enter_logs),
        })
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        if !self.active {
            return Err(PlayError::NotActive);
        }
        Ok(PlayStepResult {
            frame: u64::from(frames),
            logs: Vec::new(),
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
}

#[test]
fn session_owns_play_lifecycle_and_console_preferences() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("play-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session.push_console_entry(ConsoleEntry::info("remove on play", "test"));
    session.set_console_clear_on_play(true);
    session.set_console_error_pause_enabled(true);
    session
        .install_play_backend(LifecycleBackend::with_enter_error_log())
        .unwrap();

    session.enter_play_mode().unwrap();
    assert_eq!(session.play_session_state(), PlaySessionState::Paused);
    let console = session.snapshot().console_entries;
    assert!(!console
        .iter()
        .any(|entry| entry.message == "remove on play"));
    assert!(console.iter().any(|entry| entry.message == "runtime error"));

    session.resume_play_mode().unwrap();
    assert_eq!(session.play_session_state(), PlaySessionState::Playing);
    session.pause_play_mode().unwrap();
    assert_eq!(session.play_session_state(), PlaySessionState::Paused);
    session.step_play_mode(1).unwrap();
    assert_eq!(session.play_session_state(), PlaySessionState::Paused);
    session.resume_play_mode().unwrap();
    session.step_play_mode(1).unwrap();
    assert_eq!(session.play_session_state(), PlaySessionState::Playing);
    session.exit_play_mode().unwrap();
    assert_eq!(session.play_session_state(), PlaySessionState::Stopped);
    assert!(!session.play_backend_active());
}

#[test]
fn installing_a_backend_cannot_replace_the_running_backend() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("play-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session
        .install_play_backend(LifecycleBackend::with_enter_error_log())
        .unwrap();
    session.enter_play_mode().unwrap();

    let error = session
        .install_play_backend(LifecycleBackend::with_enter_error_log())
        .unwrap_err();

    assert!(error.contains("while play mode is active"));
    assert!(session.play_backend_active());
    assert!(session.play_session_state().is_active());
    session.exit_play_mode().unwrap();
}
