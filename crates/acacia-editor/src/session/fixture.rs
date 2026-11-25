//! A Play backend and a project to run it in, for tests here and in the
//! package editors.

use std::path::Path;

use acacia_node::NodeFile;

use crate::play::{PlayError, PlayModeBackend, PlayStepResult, PlayViewport};
use crate::session::EditorSession;

/// A Play backend whose enter or step can be told to fail.
#[derive(Debug, Default)]
pub struct FixtureBackend {
    pub active: bool,
    pub world: Option<NodeFile>,
    pub fail_enter: bool,
    pub fail_step: bool,
}

impl PlayModeBackend for FixtureBackend {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(
        &mut self,
        world: &NodeFile,
        _project_root: &Path,
    ) -> Result<PlayStepResult, PlayError> {
        if self.fail_enter {
            return Err(PlayError::backend("fixture enter failed"));
        }
        self.active = true;
        self.world = Some(world.clone());
        Ok(PlayStepResult {
            frame: 0,
            logs: Vec::new(),
        })
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        if self.fail_step {
            self.active = false;
            return Err(PlayError::backend("fixture step failed"));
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

/// A new project with one world open and `backend` installed for Play.
pub fn play_session(backend: FixtureBackend) -> (tempfile::TempDir, EditorSession) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("play-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session.new_world(Some("assets/worlds/play.acacia".to_string()));
    session.install_play_backend(backend).unwrap();
    (temp, session)
}
