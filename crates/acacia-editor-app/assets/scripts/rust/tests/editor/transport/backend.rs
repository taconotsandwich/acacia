use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

use acacia_editor::play::{
    PlayCursor, PlayError, PlayInput, PlayModeBackend, PlaySessionStart, PlayStepResult, PlayTextInput, PlayViewport,
};
use acacia_node::NodeFile;

#[derive(Debug, Default)]
pub(crate) struct Backend {
    world: Option<NodeFile>,
    pub(crate) steps: Arc<AtomicUsize>,
    /// Whether a step fails.
    pub(crate) broken: Arc<AtomicBool>,
    /// The cursor the game asks its window for.
    pub(crate) cursor: Arc<Mutex<PlayCursor>>,
    /// The text input the game asks its window for.
    pub(crate) text_input: Arc<Mutex<PlayTextInput>>,
    /// The input the editor sent the game, in order.
    pub(crate) inputs: Arc<Mutex<Vec<PlayInput>>>,
    pub(crate) pending_input: Arc<Mutex<acacia_input::injection::PendingInput>>,
}

impl PlayModeBackend for Backend {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        let PlaySessionStart { world, .. } = start;
        self.world = Some(world.clone());
        Ok(PlayStepResult::default())
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        if self.broken.load(Ordering::SeqCst) {
            return Err(PlayError::backend("the step broke"));
        }
        self.steps.fetch_add(frames as usize, Ordering::SeqCst);
        Ok(PlayStepResult::default())
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.world = None;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.world.clone().ok_or(PlayError::NotActive)
    }

    fn is_active(&self) -> bool {
        self.world.is_some()
    }

    fn scripts_loaded(&self) -> bool {
        false
    }

    fn cursor(&self) -> PlayCursor {
        *self.cursor.lock().unwrap()
    }

    fn text_input(&self) -> PlayTextInput {
        *self.text_input.lock().unwrap()
    }

    fn send_input(&mut self, input: PlayInput) -> Result<(), PlayError> {
        if let PlayInput::Keys(keys) = &input {
            self.pending_input.lock().unwrap().queue_keyboard_held(keys);
        }
        // A freed cursor reads free to the game, as it does in the play child.
        if input == PlayInput::FreeCursor {
            let mut cursor = self.cursor.lock().unwrap();
            *cursor = PlayCursor {
                icon: cursor.icon,
                ..PlayCursor::FREE
            };
        }
        self.inputs.lock().unwrap().push(input);
        Ok(())
    }
}
