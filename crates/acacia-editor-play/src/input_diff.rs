use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{PlayInputAction, PlayInputActionKey, PlayInputState};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlayInputQuery {
    pub since: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct PlayInputDiff {
    pub revision: u64,
    pub reset: bool,
    /// Non-action state, only when it changes. Actions travel separately.
    pub state: Option<PlayInputState>,
    pub actions: Vec<PlayInputAction>,
    pub removed: Vec<PlayInputActionKey>,
}

impl PlayInputDiff {
    pub fn whole(query: PlayInputQuery, mut state: PlayInputState) -> Self {
        Self {
            revision: query.since + 1,
            reset: true,
            actions: std::mem::take(&mut state.actions),
            state: Some(state),
            removed: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        !self.reset && self.state.is_none() && self.actions.is_empty() && self.removed.is_empty()
    }
}

#[derive(Debug, Default)]
pub struct PlayInputTracker {
    revision: u64,
    state: Option<PlayInputState>,
    actions: BTreeMap<PlayInputActionKey, PlayInputAction>,
}

impl PlayInputTracker {
    pub fn diff(&mut self, query: PlayInputQuery, mut state: PlayInputState) -> PlayInputDiff {
        let reset = query.since == 0 || query.since != self.revision;
        let actions: BTreeMap<_, _> = std::mem::take(&mut state.actions)
            .into_iter()
            .map(|action| (action.key(), action))
            .collect();
        let mut diff = PlayInputDiff {
            revision: self.revision,
            reset,
            state: (reset || self.state.as_ref() != Some(&state)).then(|| state.clone()),
            actions: actions
                .iter()
                .filter(|(key, action)| reset || self.actions.get(key) != Some(action))
                .map(|(_, action)| action.clone())
                .collect(),
            removed: if reset {
                Vec::new()
            } else {
                self.actions
                    .keys()
                    .filter(|key| !actions.contains_key(key))
                    .cloned()
                    .collect()
            },
        };
        self.state = Some(state);
        self.actions = actions;
        if !diff.is_empty() {
            self.revision += 1;
            diff.revision = self.revision;
        }
        diff
    }
}

#[derive(Clone, Debug, Default)]
pub struct PlayInputMirror {
    revision: u64,
    state: PlayInputState,
}

impl PlayInputMirror {
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn state(&self) -> &PlayInputState {
        &self.state
    }

    pub fn apply(&mut self, diff: PlayInputDiff) -> bool {
        self.revision = diff.revision;
        if diff.is_empty() {
            return false;
        }
        let mut next = diff.state.unwrap_or_else(|| self.state.clone());
        let mut actions: BTreeMap<_, _> = if diff.reset {
            BTreeMap::new()
        } else {
            self.state
                .actions
                .iter()
                .map(|action| (action.key(), action.clone()))
                .collect()
        };
        for key in diff.removed {
            actions.remove(&key);
        }
        for action in diff.actions {
            actions.insert(action.key(), action);
        }
        next.actions = actions.into_values().collect();
        let changed = self.state != next;
        self.state = next;
        changed
    }
}
