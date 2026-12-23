use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

use acacia_editor::play::{
    PlayCursor, PlayError, PlayInput, PlayLaunchValue, PlayModeBackend, PlaySessionStart, PlayStepResult,
    PlayTextInput, PlayViewport,
};
use acacia_node::NodeFile;

/// What a test sees of one game of Play, and what it wants of it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Stage {
    /// The world the game runs, or none once it ended.
    pub(crate) world: Arc<Mutex<Option<NodeFile>>>,
    /// The input the editor sent this game, in order.
    pub(crate) inputs: Arc<Mutex<Vec<PlayInput>>>,
    /// Whether the game ends in its next step.
    pub(crate) ends: Arc<AtomicBool>,
}

/// A game that draws nothing. The games of a plan share all but their stages.
#[derive(Clone, Debug, Default)]
pub(crate) struct Backend {
    stage: Stage,
    /// The stage of every game that started, in the order they did.
    pub(crate) started: Arc<Mutex<Vec<Stage>>>,
    pub(crate) steps: Arc<AtomicUsize>,
    /// Whether a step fails.
    pub(crate) broken: Arc<AtomicBool>,
    /// The cursor the game asks its window for.
    pub(crate) cursor: Arc<Mutex<PlayCursor>>,
    /// The text input the game asks its window for.
    pub(crate) text_input: Arc<Mutex<PlayTextInput>>,
    /// The input the editor sent the games, in order.
    pub(crate) inputs: Arc<Mutex<Vec<PlayInput>>>,
    pub(crate) pending_input: Arc<Mutex<acacia_input::injection::PendingInput>>,
    /// The launch values the next game that steps publishes.
    pub(crate) publishes: Arc<Mutex<Vec<PlayLaunchValue>>>,
}

impl PlayModeBackend for Backend {
    fn set_viewport(&mut self, _viewport: PlayViewport) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        let PlaySessionStart { world, .. } = start;
        self.stage = Stage::default();
        *self.stage.world.lock().unwrap() = Some(world.clone());
        self.started.lock().unwrap().push(self.stage.clone());
        Ok(PlayStepResult::default())
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        if self.broken.load(Ordering::SeqCst) {
            return Err(PlayError::backend("the step broke"));
        }
        if self.stage.ends.load(Ordering::SeqCst) {
            self.exit()?;
            return Err(PlayError::backend("the game ended"));
        }
        self.steps.fetch_add(frames as usize, Ordering::SeqCst);
        Ok(PlayStepResult {
            published_values: std::mem::take(&mut *self.publishes.lock().unwrap()),
            ..PlayStepResult::default()
        })
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        *self.stage.world.lock().unwrap() = None;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.stage.world.lock().unwrap().clone().ok_or(PlayError::NotActive)
    }

    fn new_instance(&self) -> Option<Box<dyn PlayModeBackend + Send>> {
        Some(Box::new(Self {
            stage: Stage::default(),
            ..self.clone()
        }))
    }

    fn is_active(&self) -> bool {
        self.stage.world.lock().unwrap().is_some()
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
        self.stage.inputs.lock().unwrap().push(input.clone());
        self.inputs.lock().unwrap().push(input);
        Ok(())
    }
}
