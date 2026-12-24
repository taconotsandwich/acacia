use std::collections::BTreeMap;
use std::sync::Arc;

use crate::play::{
    PlayComposition, PlayError, PlayGamepadValue, PlayInput, PlayInputMirror, PlayInputQuery, PlayInputState,
};
use crate::session::EditorSession;

use super::GameViewSetup;
use super::error::{PlayKeyError, SessionPlayError};
use super::instance::PlayInstance;

/// The checks of the key names the editor sends a play session: each linked
/// package that reads keys checks the names it knows.
pub struct PlayKeyCheck(pub fn(&str) -> Result<(), PlayKeyError>);

#[derive(Debug, Default)]
pub(super) struct PlayInputView {
    mirror: PlayInputMirror,
    state: Arc<PlayInputState>,
    visible: bool,
    trace_paused: bool,
    error: Option<String>,
}

impl PlayInputView {
    pub(super) fn reset(&mut self) {
        self.mirror = PlayInputMirror::default();
        self.state = Arc::default();
        self.error = None;
        self.trace_paused = false;
    }

    /// Hand the panel that shows this input to `next`, with the pause of
    /// its trace.
    pub(super) fn hand_panel_to(&mut self, next: &mut Self) {
        next.visible = std::mem::take(&mut self.visible);
        next.trace_paused = std::mem::take(&mut self.trace_paused);
    }
}

/// The keys, buttons and sticks a game holds, and the text it composes, as the
/// editor sent them. A key or button stays down, and a composition open,
/// until the editor says otherwise.
#[derive(Debug, Default)]
pub(super) struct HeldInput {
    keys: bool,
    /// Where the pointer is while a button of it is down.
    pointer: Option<(f32, f32)>,
    /// The gamepad controls away from their rest, by pad and name, with what
    /// puts each back.
    gamepads: BTreeMap<(u32, String), PlayGamepadValue>,
    composing: bool,
}

impl HeldInput {
    fn follow(&mut self, input: &PlayInput) {
        match input {
            PlayInput::Keys(keys) => self.keys = !keys.is_empty(),
            PlayInput::KeyText { .. } => self.keys = true,
            PlayInput::Pointer { x, y, buttons } => self.pointer = (!buttons.is_empty()).then_some((*x, *y)),
            PlayInput::Gamepad { pad, control, value } => {
                let rest = match value {
                    PlayGamepadValue::Button(_) => PlayGamepadValue::Button(false),
                    PlayGamepadValue::Axis(_) => PlayGamepadValue::Axis(0.0),
                };
                let control = (*pad, control.clone());
                if *value == rest {
                    self.gamepads.remove(&control);
                } else {
                    self.gamepads.insert(control, rest);
                }
            }
            PlayInput::Composition(step) => self.composing = *step != PlayComposition::Ended,
            PlayInput::KeyLabels(_)
            | PlayInput::Text(_)
            | PlayInput::Scroll { .. }
            | PlayInput::MouseMotion { .. }
            | PlayInput::FreeCursor => {}
        }
    }

    /// The input that ends an open composition and lets go of everything
    /// held.
    fn releases(&self) -> Vec<PlayInput> {
        let composition = self.composing.then_some(PlayInput::Composition(PlayComposition::Ended));
        let keys = self.keys.then(|| PlayInput::Keys(Vec::new()));
        let pointer = self.pointer.map(|(x, y)| PlayInput::Pointer {
            x,
            y,
            buttons: Vec::new(),
        });
        let gamepads = self.gamepads.iter().map(|((pad, control), rest)| PlayInput::Gamepad {
            pad: *pad,
            control: control.clone(),
            value: *rest,
        });
        composition
            .into_iter()
            .chain(keys)
            .chain(pointer)
            .chain(gamepads)
            .collect()
    }
}

impl EditorSession {
    pub fn set_play_input_view(&mut self, visible: bool) {
        self.play.focused_mut().input.visible = visible;
    }

    pub fn set_play_input_trace_paused(&mut self, paused: bool) {
        self.play.focused_mut().input.trace_paused = paused;
    }

    pub fn play_input_trace_paused(&self) -> bool {
        self.play.focused().input.trace_paused
    }

    pub fn sync_play_input(&mut self) -> bool {
        self.play.focused_mut().sync_input()
    }

    pub fn play_input_snapshot(&self) -> Arc<PlayInputState> {
        Arc::clone(&self.play.focused().input.state)
    }

    pub fn play_input_error(&self) -> Option<&str> {
        self.play.focused().input.error.as_deref()
    }
}

impl PlayInstance {
    /// Fetch input only while its panel is visible. Inspection failures are
    /// displayed in that panel and do not stop the running game.
    pub(super) fn sync_input(&mut self) -> bool {
        if !self.input.visible || !self.is_running() {
            return false;
        }
        let Some(backend) = self.backend.as_mut() else {
            return false;
        };
        let input = &mut self.input;
        match backend.input_state_since(PlayInputQuery {
            since: input.mirror.revision(),
            trace: !input.trace_paused,
        }) {
            Ok(diff) => {
                let recovered = input.error.take().is_some();
                let changed = input.mirror.apply(diff);
                if changed {
                    input.state = Arc::new(input.mirror.state().clone());
                }
                recovered || changed
            }
            Err(error) => {
                let error = error.to_string();
                let changed = input.error.as_ref() != Some(&error);
                input.error = Some(error);
                changed
            }
        }
    }

    /// Tell the game the labels of the platform's keys. A headless one shows
    /// none.
    pub(super) fn send_key_labels(&mut self, game_view: &GameViewSetup) -> Result<(), PlayError> {
        if self.headless || self.key_labels_sent {
            return Ok(());
        }
        if let Some(labels) = &game_view.key_labels {
            self.backend
                .as_mut()
                .expect("play backend is installed")
                .send_input(PlayInput::KeyLabels(labels.clone()))?;
            self.key_labels_sent = true;
        }
        Ok(())
    }

    pub(super) fn input_state(&self) -> Result<PlayInputState, SessionPlayError> {
        let backend = self.backend()?;
        backend
            .input_state()
            .map_err(|error| SessionPlayError::InputStateFailed(Box::new(error)))
    }

    pub(super) fn send_input(&mut self, input: PlayInput) -> Result<(), SessionPlayError> {
        if self.is_server() {
            return Err(SessionPlayError::ServerTakesNoInput);
        }
        self.held.follow(&input);
        let backend = self.backend_mut()?;
        backend
            .send_input(input)
            .map_err(|error| SessionPlayError::SendInputFailed(Box::new(error)))
    }

    /// Let go of every key, button and stick the game holds, end the text it
    /// composes, and say whether the game did not take one of them.
    pub(super) fn release_held_input(&mut self) -> Result<(), SessionPlayError> {
        let mut outcome = Ok(());
        for release in self.held.releases() {
            outcome = outcome.and(self.send_input(release));
        }
        outcome
    }
}
