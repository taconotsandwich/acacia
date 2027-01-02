use crate::hash::HashSet;

use crate::control_path::ControlId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextInputEvent {
    CompositionEnabled,
    Preedit {
        text: String,
        selection: Option<(usize, usize)>,
    },
    Commit(String),
    CompositionDisabled,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextComposition {
    pub enabled: bool,
    pub preedit: String,
    pub selection: Option<(usize, usize)>,
}

/// The kind of text a text field or text session asks for. It picks the
/// layout of a soft or on-screen keyboard, and a password's is shown hidden.
#[repr(u8)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TextInputPurpose {
    #[default]
    Text = 0,
    Number = 1,
    Decimal = 2,
    Email = 3,
    Url = 4,
    Password = 5,
    Search = 6,
    Phone = 7,
}

#[derive(Clone)]
pub struct KeyboardState {
    pub down_this_frame: HashSet<ControlId>,
    pub held: HashSet<ControlId>,
    pub up_this_frame: HashSet<ControlId>,
    text_this_frame: String,
    text_events_this_frame: Vec<TextInputEvent>,
    composition: TextComposition,
    composed_this_frame: bool,
    submitted_this_frame: bool,
    cancelled_this_frame: bool,
}

impl KeyboardState {
    pub fn new() -> Self {
        Self {
            down_this_frame: HashSet::default(),
            held: HashSet::default(),
            up_this_frame: HashSet::default(),
            text_this_frame: String::new(),
            text_events_this_frame: Vec::new(),
            composition: TextComposition::default(),
            composed_this_frame: false,
            submitted_this_frame: false,
            cancelled_this_frame: false,
        }
    }

    pub fn begin_frame(&mut self) {
        self.down_this_frame.clear();
        self.up_this_frame.clear();
        self.text_this_frame.clear();
        self.text_events_this_frame.clear();
        self.composed_this_frame = !self.composition.preedit.is_empty();
        self.submitted_this_frame = false;
        self.cancelled_this_frame = false;
    }

    pub fn press(&mut self, id: ControlId) {
        self.down_this_frame.insert(id);
        self.held.insert(id);
    }

    pub fn release(&mut self, id: ControlId) {
        self.up_this_frame.insert(id);
        self.held.remove(&id);
    }

    pub fn is_down(&self, id: ControlId) -> bool {
        self.down_this_frame.contains(&id)
    }

    pub fn is_held(&self, id: ControlId) -> bool {
        self.held.contains(&id)
    }

    pub fn is_up(&self, id: ControlId) -> bool {
        self.up_this_frame.contains(&id)
    }

    pub fn push_text(&mut self, value: &str) {
        self.push_text_event(TextInputEvent::Commit(value.to_owned()));
    }

    pub fn text_this_frame(&self) -> &str {
        &self.text_this_frame
    }

    pub fn push_text_event(&mut self, event: TextInputEvent) {
        match &event {
            TextInputEvent::CompositionEnabled => {
                self.composition.enabled = true;
            }
            TextInputEvent::Preedit { text, selection } => {
                self.composition.enabled = true;
                self.composition.preedit.clone_from(text);
                self.composition.selection = *selection;
                self.composed_this_frame |= !text.is_empty();
            }
            TextInputEvent::Commit(text) => {
                self.text_this_frame.push_str(text);
                self.composition.preedit.clear();
                self.composition.selection = None;
            }
            TextInputEvent::CompositionDisabled => {
                self.composition = TextComposition::default();
            }
        }
        self.text_events_this_frame.push(event);
    }

    pub fn text_events_this_frame(&self) -> &[TextInputEvent] {
        &self.text_events_this_frame
    }

    pub fn composition(&self) -> &TextComposition {
        &self.composition
    }

    /// Whether the input method composed this frame: it held a composition
    /// when the frame began, or reported one since. An Enter or Escape it
    /// took to commit or drop that composition is not the player's.
    pub fn composed_this_frame(&self) -> bool {
        self.composed_this_frame
    }

    /// Record that the player submitted the text this frame: Enter outside a
    /// composition, or Done on an on-screen keyboard.
    pub fn submit(&mut self) {
        self.submitted_this_frame = true;
    }

    /// Record that the player cancelled the text this frame: Escape outside a
    /// composition, or Cancel on an on-screen keyboard.
    pub fn cancel(&mut self) {
        self.cancelled_this_frame = true;
    }

    /// Whether the player submitted the text this frame; see [`Self::submit`].
    pub fn submitted_this_frame(&self) -> bool {
        self.submitted_this_frame
    }

    /// Whether the player cancelled the text this frame; see [`Self::cancel`].
    pub fn cancelled_this_frame(&self) -> bool {
        self.cancelled_this_frame
    }
}

impl Default for KeyboardState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "../tests/raw/keyboard/mod.rs"]
mod tests;
