use acacia_editor::dock::controller::DockWindow;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputContext {
    Text,
    Graph,
    Game,
    Viewport,
    Control,
}

#[derive(Debug)]
struct Owner {
    window: DockWindow,
    context: InputContext,
    claim: String,
}

/// Native focus events may arrive after a replacement control has gained focus.
/// Only the current claim can release command ownership; an old field's blur
/// cannot enable shortcuts or steal focus from a newer field or canvas.
#[derive(Default, Debug)]
pub struct InputFocus {
    generation: u64,
    owner: Option<Owner>,
}

impl InputFocus {
    pub fn claim(
        &mut self,
        window: DockWindow,
        context: InputContext,
    ) -> (String, Option<InputContext>) {
        self.generation = self
            .generation
            .checked_add(1)
            .expect("input focus generation exhausted");
        let claim = self.generation.to_string();
        let previous = self.owner.replace(Owner {
            window,
            context,
            claim: claim.clone(),
        });
        (claim, previous.map(|owner| owner.context))
    }

    pub fn release(&mut self, window: &DockWindow, claim: &str) -> Option<InputContext> {
        if self
            .owner
            .as_ref()
            .is_some_and(|owner| &owner.window == window && owner.claim == claim)
        {
            return self.owner.take().map(|owner| owner.context);
        }
        None
    }

    pub fn clear_window(&mut self, window: &DockWindow) -> Option<InputContext> {
        if self
            .owner
            .as_ref()
            .is_some_and(|owner| &owner.window == window)
        {
            return self.owner.take().map(|owner| owner.context);
        }
        None
    }

    pub fn text_focused(&self) -> bool {
        self.owner
            .as_ref()
            .is_some_and(|owner| owner.context == InputContext::Text)
    }

    pub fn graph_focused(&self, window: &DockWindow) -> bool {
        self.owner
            .as_ref()
            .is_some_and(|owner| &owner.window == window && owner.context == InputContext::Graph)
    }

    pub fn unclaimed(&self) -> bool {
        self.owner.is_none()
    }

    pub fn owns(&self, window: &DockWindow, claim: &str) -> bool {
        self.owner
            .as_ref()
            .is_some_and(|owner| &owner.window == window && owner.claim == claim)
    }
}

#[cfg(test)]
#[path = "tests/input_focus.rs"]
mod tests;
