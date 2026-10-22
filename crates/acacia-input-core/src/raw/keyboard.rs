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

#[derive(Clone)]
pub struct KeyboardState {
    pub down_this_frame: HashSet<ControlId>,
    pub held: HashSet<ControlId>,
    pub up_this_frame: HashSet<ControlId>,
    text_this_frame: String,
    text_events_this_frame: Vec<TextInputEvent>,
    composition: TextComposition,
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
        }
    }

    pub fn begin_frame(&mut self) {
        self.down_this_frame.clear();
        self.up_this_frame.clear();
        self.text_this_frame.clear();
        self.text_events_this_frame.clear();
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
}

impl Default for KeyboardState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "../tests/raw/keyboard/mod.rs"]
mod tests;
