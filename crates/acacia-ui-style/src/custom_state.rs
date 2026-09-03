//! The one store of custom presentation state names.
//!
//! A custom state is a name an author writes as `:state(name)` and a runtime
//! surface sets through the presentation `TrySetState` command. Both halves
//! have to agree on one identity for it, so the name is interned here once and
//! everything downstream carries the [`UiStateId`] this store handed out: a
//! parsed selector matches by comparing two numbers, a mounted element stores
//! the states it has as numbers, and the presentation ABI passes the same
//! number across the language boundary. Nothing keeps a second table of names.
//!
//! Identity is per process and is never serialized. A compiled document stores
//! the selector text the author wrote, so a document compiled by one process
//! and mounted by another agrees on the name and interns it again here.

use std::collections::HashMap;
use std::sync::{LazyLock, PoisonError, RwLock};

use acacia_ui_api::UiStateId;

/// Every custom state name seen so far, and the identifier each was given.
#[derive(Default)]
struct CustomStates {
    ids: HashMap<String, UiStateId>,
    names: Vec<String>,
}

impl CustomStates {
    /// The identifier of `name`, assigning the next one when it is new.
    ///
    /// Identifiers start at one: `UiStateId::ZERO` is the reserved identity
    /// that names no state, so a zeroed ABI field can never be mistaken for
    /// the first interned name.
    fn intern(&mut self, name: &str) -> UiStateId {
        if let Some(id) = self.ids.get(name) {
            return *id;
        }
        let id = UiStateId::new(self.names.len() as u32 + 1);
        self.names.push(name.to_owned());
        self.ids.insert(name.to_owned(), id);
        id
    }

    fn id(&self, name: &str) -> Option<UiStateId> {
        self.ids.get(name).copied()
    }

    fn name(&self, state: UiStateId) -> Option<&str> {
        let index = (state.get() as usize).checked_sub(1)?;
        self.names.get(index).map(String::as_str)
    }
}

static CUSTOM_STATES: LazyLock<RwLock<CustomStates>> =
    LazyLock::new(|| RwLock::new(CustomStates::default()));

/// The identifier `name` is known by, assigning one the first time the name is
/// seen.
///
/// This is how a name becomes a state: the selector parser interns what an
/// author wrote inside `:state()`, and a runtime surface interns the name it
/// was asked to set. Interning the same name again always answers with the
/// same identifier, so the two meet at one number without either side telling
/// the other what it did.
pub fn intern_custom_state(name: &str) -> UiStateId {
    if let Some(id) = custom_state_id(name) {
        return id;
    }
    CUSTOM_STATES
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .intern(name)
}

/// The identifier `name` was given, or `None` when nothing has named it yet.
///
/// A reader that must not create a state uses this: a query for a name no
/// selector mentions and no surface has set answers `None` instead of growing
/// the store.
pub fn custom_state_id(name: &str) -> Option<UiStateId> {
    CUSTOM_STATES
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .id(name)
}

/// The name `state` was interned under, or `None` when it names no state.
///
/// Every identifier that exists came from [`intern_custom_state`], so this
/// answers for all of them; `UiStateId::ZERO` and a number no interning
/// produced answer `None`.
pub fn custom_state_name(state: UiStateId) -> Option<String> {
    CUSTOM_STATES
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .name(state)
        .map(str::to_owned)
}

#[cfg(test)]
#[path = "tests/custom_state/mod.rs"]
mod tests;
