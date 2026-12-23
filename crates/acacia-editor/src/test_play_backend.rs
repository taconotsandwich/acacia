//! A play backend for the tests of this crate and of the package editor
//! crates that drive play through the editor: it runs no game, and keeps
//! what the editor sends it for the test to read.

use crate::play::{PlayError, PlayInput, PlayViewport};
use crate::session::EditorSession;
use acacia_node::NodeFile;

/// A play backend that runs no game and records what it is sent.
#[derive(Debug, Default)]
pub struct Backend {
    pub world: Option<NodeFile>,
    /// What the running game reports in place of the world it entered with.
    pub live: Option<NodeFile>,
    pub fail_step: bool,
    pub steps: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    pub fail_enter: bool,
    pub fail_exit: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Every viewport the session sent, oldest first.
    pub viewports: std::sync::Arc<std::sync::Mutex<Vec<PlayViewport>>>,
    /// How many times the session asked for the running world.
    pub snapshots: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// Every input the session sent, oldest first.
    pub inputs: std::sync::Arc<std::sync::Mutex<Vec<PlayInput>>>,
    pub reloads: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    pub without_managed_scripts: bool,
    pub script_image: Option<std::path::PathBuf>,
    pub entered_images: std::sync::Arc<std::sync::Mutex<Vec<Vec<u8>>>>,
}

impl Backend {
    /// Every input the editor sends the backend, oldest first, as it sends
    /// them.
    pub fn inputs(&self) -> std::sync::Arc<std::sync::Mutex<Vec<PlayInput>>> {
        std::sync::Arc::clone(&self.inputs)
    }
}

impl crate::play::PlayModeBackend for Backend {
    fn set_viewport(&mut self, viewport: PlayViewport) -> Result<(), PlayError> {
        self.viewports.lock().unwrap().push(viewport);
        Ok(())
    }
    fn enter(&mut self, start: crate::play::PlaySessionStart<'_>) -> Result<crate::play::PlayStepResult, PlayError> {
        let crate::play::PlaySessionStart { world, .. } = start;
        if let Some(path) = &self.script_image {
            self.entered_images
                .lock()
                .unwrap()
                .push(std::fs::read(path).map_err(|error| PlayError::backend(error.to_string()))?);
        }
        self.world = Some(world.clone());
        if self.fail_enter {
            return Err(PlayError::backend("entry callback failed"));
        }
        Ok(crate::play::PlayStepResult {
            frame: 0,
            ..crate::play::PlayStepResult::default()
        })
    }
    fn step(&mut self, frames: u32) -> Result<crate::play::PlayStepResult, PlayError> {
        if self.fail_step {
            self.world = None;
            return Err(PlayError::backend("step callback failed"));
        }
        self.steps
            .fetch_add(frames as usize, std::sync::atomic::Ordering::SeqCst);
        Ok(crate::play::PlayStepResult {
            frame: u64::from(frames),
            ..crate::play::PlayStepResult::default()
        })
    }
    fn exit(&mut self) -> Result<(), PlayError> {
        if self.fail_exit.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(PlayError::backend("exit callback failed"));
        }
        self.world = None;
        Ok(())
    }
    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.snapshots.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let world = self.world.as_ref().ok_or(PlayError::NotActive)?;
        Ok(self.live.as_ref().unwrap_or(world).clone())
    }
    fn is_active(&self) -> bool {
        self.world.is_some()
    }
    fn scripts_loaded(&self) -> bool {
        !self.without_managed_scripts
    }
    fn send_input(&mut self, input: PlayInput) -> Result<(), PlayError> {
        self.inputs.lock().unwrap().push(input);
        Ok(())
    }
    fn reload_scripts(&mut self, _root: &std::path::Path) -> Result<crate::play::ScriptReloadResult, PlayError> {
        self.reloads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(crate::play::ScriptReloadResult {
            mode: acacia_scripting_core::ScriptReloadMode::Patch,
            message: "Reloaded scripts".into(),
        })
    }
}

/// An editor session on a new world that plays through `backend`.
pub fn session(backend: impl crate::play::PlayModeBackend + Send + 'static) -> EditorSession {
    let mut state = crate::state::EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let mut session = EditorSession::from_state(state);
    session.install_play_backend(backend).unwrap();
    session
}
