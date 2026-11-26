//! A play backend for the tests of this crate and of the package editor
//! crates that drive play through the editor: it runs no game, and keeps
//! what the editor sends it for the test to read.

use acacia_editor::play::{PlayError, PlayInput, PlayViewport};
use acacia_editor::session::EditorSession;
use acacia_node::NodeFile;

/// A play backend that runs no game and records what it is sent.
#[derive(Debug, Default)]
pub struct Backend {
    pub(crate) world: Option<NodeFile>,
    /// What the running game reports in place of the world it entered with.
    pub(crate) live: Option<NodeFile>,
    pub(crate) fail_step: bool,
    pub(crate) steps: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    pub(crate) fail_enter: bool,
    pub(crate) fail_exit: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Every viewport the session sent, oldest first.
    pub(crate) viewports: std::sync::Arc<std::sync::Mutex<Vec<PlayViewport>>>,
    /// How many times the session asked for the running world.
    pub(crate) snapshots: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// Every input the session sent, oldest first.
    pub(crate) inputs: std::sync::Arc<std::sync::Mutex<Vec<PlayInput>>>,
    pub(crate) reloads: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    pub(crate) without_managed_scripts: bool,
    pub(crate) script_image: Option<std::path::PathBuf>,
    pub(crate) entered_images: std::sync::Arc<std::sync::Mutex<Vec<Vec<u8>>>>,
}

impl Backend {
    /// Every input the editor sends the backend, oldest first, as it sends
    /// them.
    pub fn inputs(&self) -> std::sync::Arc<std::sync::Mutex<Vec<PlayInput>>> {
        std::sync::Arc::clone(&self.inputs)
    }
}

impl acacia_editor::play::PlayModeBackend for Backend {
    fn set_viewport(&mut self, viewport: PlayViewport) -> Result<(), PlayError> {
        self.viewports.lock().unwrap().push(viewport);
        Ok(())
    }
    fn enter(
        &mut self,
        world: &NodeFile,
        _root: &std::path::Path,
    ) -> Result<acacia_editor::play::PlayStepResult, PlayError> {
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
        Ok(acacia_editor::play::PlayStepResult {
            frame: 0,
            logs: Vec::new(),
        })
    }
    fn step(&mut self, frames: u32) -> Result<acacia_editor::play::PlayStepResult, PlayError> {
        if self.fail_step {
            self.world = None;
            return Err(PlayError::backend("step callback failed"));
        }
        self.steps
            .fetch_add(frames as usize, std::sync::atomic::Ordering::SeqCst);
        Ok(acacia_editor::play::PlayStepResult {
            frame: u64::from(frames),
            logs: Vec::new(),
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
        self.snapshots
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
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
    fn reload_scripts(
        &mut self,
        _root: &std::path::Path,
    ) -> Result<acacia_editor::play::ScriptReloadResult, PlayError> {
        self.reloads
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(acacia_editor::play::ScriptReloadResult {
            mode: acacia_editor::play::ScriptReloadMode::Patch,
            message: "Reloaded scripts".into(),
        })
    }
}

/// An editor session on a new world that plays through `backend`.
pub fn session(
    backend: impl acacia_editor::play::PlayModeBackend + Send + 'static,
) -> EditorSession {
    let mut state = acacia_editor::state::EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let mut session = EditorSession::from_state(state);
    session.install_play_backend(backend).unwrap();
    session
}
