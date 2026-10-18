use acacia_editor::play::{PlayError, PlayViewport};
use acacia_editor::session::EditorSession;
use acacia_node::NodeFile;

#[derive(Debug, Default)]
pub(crate) struct Backend {
    pub(crate) world: Option<NodeFile>,
    /// What the running game reports in place of the world it entered with.
    pub(crate) live: Option<NodeFile>,
    pub(crate) fail_step: bool,
    pub(crate) steps: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    pub(crate) fail_enter: bool,
    /// Every viewport the session sent, oldest first.
    pub(crate) viewports: std::sync::Arc<std::sync::Mutex<Vec<PlayViewport>>>,
    /// How many times the session asked for the running world.
    pub(crate) snapshots: std::sync::Arc<std::sync::atomic::AtomicUsize>,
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
        true
    }
    fn reload_scripts(
        &mut self,
        _root: &std::path::Path,
    ) -> Result<acacia_editor::play::ScriptReloadResult, PlayError> {
        Ok(acacia_editor::play::ScriptReloadResult {
            mode: acacia_editor::play::ScriptReloadMode::Patch,
            message: "Reloaded scripts".into(),
        })
    }
}

pub(crate) fn session(
    backend: impl acacia_editor::play::PlayModeBackend + Send + 'static,
) -> EditorSession {
    let mut state = acacia_editor::state::EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let mut session = EditorSession::from_state(state);
    session.install_play_backend(backend).unwrap();
    session
}
