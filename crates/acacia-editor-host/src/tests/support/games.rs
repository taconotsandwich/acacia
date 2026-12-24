//! Games of Play that run nothing, as many as a plan starts.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use acacia_editor::play::{
    PlayError, PlayModeBackend, PlaySessionStart, PlayStepResult, PlayViewport, ScriptReloadResult,
};
use acacia_node::NodeFile;

/// The backend of one game. The games of a plan share all but their worlds.
#[derive(Clone, Debug, Default)]
pub(crate) struct Games {
    world: Option<NodeFile>,
    /// How many times a game reloaded its scripts.
    pub(crate) reloads: Arc<AtomicUsize>,
    /// Whether the next game that steps crashes.
    pub(crate) crash: Arc<AtomicBool>,
}

impl PlayModeBackend for Games {
    fn set_viewport(&mut self, _: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        self.world = Some(start.world.clone());
        Ok(PlayStepResult::default())
    }

    fn step(&mut self, _: u32) -> Result<PlayStepResult, PlayError> {
        if self.crash.swap(false, Ordering::SeqCst) {
            self.world = None;
            return Err(PlayError::backend("the game crashed"));
        }
        Ok(PlayStepResult::default())
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.world = None;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.world.clone().ok_or(PlayError::NotActive)
    }

    fn new_instance(&self) -> Option<Box<dyn PlayModeBackend + Send>> {
        Some(Box::new(Self {
            world: None,
            ..self.clone()
        }))
    }

    fn is_active(&self) -> bool {
        self.world.is_some()
    }

    fn scripts_loaded(&self) -> bool {
        true
    }

    fn reload_scripts(&mut self, _: &Path) -> Result<ScriptReloadResult, PlayError> {
        self.reloads.fetch_add(1, Ordering::SeqCst);
        Ok(ScriptReloadResult {
            mode: acacia_scripting_core::ScriptReloadMode::Patch,
            message: "Reloaded scripts".into(),
        })
    }
}
