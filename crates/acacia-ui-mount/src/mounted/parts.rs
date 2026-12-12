//! Resolved styles and interaction states for element parts that carry no layout
//! node of their own.
//!
//! A part is addressed by `(owner, slot)` and keeps its own [`PseudoState`]
//! separate from its owner's. Styles resolve through the full CSS cascade
//! against the owner's computed style, with one resting style and an optional
//! state-specific style when the part's state is non-empty.

use std::collections::HashMap;

use acacia_ui_style::{ComputedStyle, PseudoElement, PseudoState};

#[derive(Clone, Debug, PartialEq)]
struct PartEntry {
    rest: Option<ComputedStyle>,
    active: Option<(PseudoState, ComputedStyle)>,
}

/// Per-part style and state table on a mounted document.
#[derive(Clone, Debug, Default)]
pub struct PartStyles {
    states: HashMap<(u32, PseudoElement), PseudoState>,
    styles: HashMap<(u32, PseudoElement), PartEntry>,
}

impl PartStyles {
    /// Current interaction state of `(owner, slot)`.
    pub fn state(&self, owner: u32, slot: PseudoElement) -> PseudoState {
        self.states
            .get(&(owner, slot))
            .copied()
            .unwrap_or_else(PseudoState::empty)
    }

    /// Every owner currently holding a non-empty interaction state for `slot`.
    pub fn owners_with_state(&self, slot: PseudoElement) -> Vec<u32> {
        self.states
            .keys()
            .filter_map(|&(owner, part)| (part == slot).then_some(owner))
            .collect()
    }

    /// Update the interaction state of `(owner, slot)`, returning `true` when it
    /// changed.
    pub fn set_state(&mut self, owner: u32, slot: PseudoElement, state: PseudoState) -> bool {
        let current = self.state(owner, slot);
        if current == state {
            return false;
        }
        if state.is_empty() {
            self.states.remove(&(owner, slot));
        } else {
            self.states.insert((owner, slot), state);
        }
        true
    }

    /// Resolved style for `(owner, slot)` in its current part state.
    pub fn get(&self, owner: u32, slot: PseudoElement) -> Option<&ComputedStyle> {
        self.get_in_state(owner, slot, self.state(owner, slot))
    }

    /// Resolved style for `(owner, slot)` in `state`, falling back to the
    /// resting style when no state-specific style matches.
    pub fn get_in_state(&self, owner: u32, slot: PseudoElement, state: PseudoState) -> Option<&ComputedStyle> {
        let entry = self.styles.get(&(owner, slot))?;
        if !state.is_empty()
            && let Some((active_state, style)) = &entry.active
            && *active_state == state
        {
            return Some(style);
        }
        entry.rest.as_ref()
    }

    /// Store the resolved resting and state-specific styles for `(owner, slot)`,
    /// returning `true` when the stored styles changed.
    pub(crate) fn reconcile(
        &mut self,
        owner: u32,
        slot: PseudoElement,
        rest: Option<ComputedStyle>,
        active: Option<(PseudoState, ComputedStyle)>,
    ) -> bool {
        let next = if rest.is_none() && active.is_none() {
            None
        } else {
            Some(PartEntry { rest, active })
        };
        let key = (owner, slot);
        if self.styles.get(&key) == next.as_ref() {
            return false;
        }
        match next {
            Some(entry) => {
                self.styles.insert(key, entry);
            }
            None => {
                self.styles.remove(&key);
            }
        }
        true
    }

    /// Drop every part state and style owned by `owner`.
    pub(crate) fn clear_node(&mut self, owner: u32) {
        self.states.retain(|&(node, _), _| node != owner);
        self.styles.retain(|&(node, _), _| node != owner);
    }

    /// Drop every stored part state and style.
    pub fn clear(&mut self) {
        self.states.clear();
        self.styles.clear();
    }
}
