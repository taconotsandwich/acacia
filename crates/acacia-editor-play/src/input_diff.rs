use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{PlayInputAction, PlayInputActionKey, PlayInputState, PlayInputTraceEntry};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlayInputQuery {
    pub since: u64,
    /// Include intent-log entries; false leaves the trace cursor unchanged.
    pub trace: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct PlayInputDiff {
    pub revision: u64,
    pub reset: bool,
    /// Metadata only when it changes. Actions and trace entries travel separately.
    pub state: Option<PlayInputState>,
    pub actions: Vec<PlayInputAction>,
    pub removed: Vec<PlayInputActionKey>,
    pub trace: Vec<PlayInputTraceEntry>,
    pub trace_reset: bool,
}

impl PlayInputDiff {
    pub fn whole(query: PlayInputQuery, mut state: PlayInputState) -> Self {
        let trace = std::mem::take(&mut state.trace);
        Self {
            trace: if query.trace { trace } else { Vec::new() },
            trace_reset: query.trace,
            revision: query.since + 1,
            reset: true,
            actions: std::mem::take(&mut state.actions),
            state: Some(state),
            removed: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        !self.reset
            && self.state.is_none()
            && self.actions.is_empty()
            && self.removed.is_empty()
            && self.trace.is_empty()
            && !self.trace_reset
    }
}

#[derive(Debug, Default)]
pub struct PlayInputTracker {
    revision: u64,
    state: Option<PlayInputState>,
    actions: BTreeMap<PlayInputActionKey, PlayInputAction>,
    trace_cursors: BTreeMap<u32, u64>,
    trace_needs_reset: bool,
}

impl PlayInputTracker {
    pub fn diff(&mut self, query: PlayInputQuery, mut state: PlayInputState) -> PlayInputDiff {
        let reset = query.since == 0 || query.since != self.revision;
        self.trace_needs_reset |= reset;
        let trace_reset = query.trace && self.trace_needs_reset;
        let retained = std::mem::take(&mut state.trace);
        let trace = if query.trace {
            if trace_reset {
                self.trace_cursors.clear();
            }
            let entries: Vec<_> = retained
                .into_iter()
                .filter(|entry| {
                    entry.sequence > self.trace_cursors.get(&entry.user).copied().unwrap_or(0)
                })
                .collect();
            for entry in &entries {
                let cursor = self.trace_cursors.entry(entry.user).or_default();
                *cursor = (*cursor).max(entry.sequence);
            }
            self.trace_needs_reset = false;
            entries
        } else {
            Vec::new()
        };
        let actions: BTreeMap<_, _> = std::mem::take(&mut state.actions)
            .into_iter()
            .map(|action| (action.key(), action))
            .collect();
        let mut diff = PlayInputDiff {
            revision: self.revision,
            reset,
            trace,
            trace_reset,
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
        next.trace = if diff.trace_reset {
            Vec::new()
        } else {
            self.state.trace.clone()
        };
        next.trace.extend(diff.trace);
        const TRACE_CAPACITY: usize = 512;
        if next.trace.len() > TRACE_CAPACITY {
            next.trace.drain(..next.trace.len() - TRACE_CAPACITY);
        }
        let changed = self.state != next;
        self.state = next;
        changed
    }
}
