use crate::InputUser;
use crate::hash::HashMap;
use crate::rebind::{InputBindingSlot, InputRebindStatus};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct InputRebind {
    pub(crate) user: InputUser,
    pub(crate) id: u64,
}

impl InputRebind {
    pub fn user(self) -> InputUser {
        self.user
    }
    pub fn id(self) -> u64 {
        self.id
    }
    pub(crate) fn from_raw(user: InputUser, id: u64) -> Self {
        Self { user, id }
    }
}

#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct InputRebindOptions {
    pub cancel_with: Option<String>,
    /// How many seconds the rebind waits for a control; zero waits forever.
    pub timeout: f64,
    pub conflicts: super::InputConflictPolicy,
}

impl InputRebindOptions {
    /// Replaces [`Self::cancel_with`].
    pub fn with_cancel_with(mut self, cancel_with: impl Into<String>) -> Self {
        self.cancel_with = Some(cancel_with.into());
        self
    }

    /// Replaces [`Self::timeout`].
    pub fn with_timeout(mut self, timeout: f64) -> Self {
        self.timeout = timeout;
        self
    }

    /// Replaces [`Self::conflicts`].
    pub fn with_conflicts(mut self, conflicts: super::InputConflictPolicy) -> Self {
        self.conflicts = conflicts;
        self
    }
}

#[derive(Debug, Clone)]
pub struct InputRebindFinished {
    pub rebind: InputRebind,
    pub slot: InputBindingSlot,
    pub status: InputRebindStatus,
    pub swapped_with: Option<InputBindingSlot>,
}

impl acacia_ecs::Event for InputRebindFinished {}

#[derive(Debug, Clone)]
pub(crate) struct RebindOperation {
    pub conflicts: super::InputConflictPolicy,
    pub slot: InputBindingSlot,
    pub status: InputRebindStatus,
    pub swapped_with: Option<InputBindingSlot>,
}

#[derive(Default)]
pub(crate) struct RebindOperations {
    next_id: u64,
    pub active: Option<u64>,
    pub records: HashMap<u64, RebindOperation>,
    pub finished: Vec<InputRebindFinished>,
}

impl RebindOperations {
    pub(crate) fn clear(&mut self) {
        self.active = None;
        self.records.clear();
        self.finished.clear();
    }

    pub fn begin(&mut self, slot: InputBindingSlot, conflicts: super::InputConflictPolicy) -> InputRebind {
        self.finish(InputRebindStatus::Canceled);
        self.next_id = self.next_id.checked_add(1).expect("rebind handles exhausted");
        let handle = InputRebind {
            user: slot.user(),
            id: self.next_id,
        };
        self.records.insert(
            handle.id,
            RebindOperation {
                slot,
                status: InputRebindStatus::Listening,
                conflicts,
                swapped_with: None,
            },
        );
        self.active = Some(handle.id);
        handle
    }

    pub fn finish(&mut self, status: InputRebindStatus) {
        if matches!(status, InputRebindStatus::Listening) {
            return;
        }
        if let Some(id) = self.active.take() {
            let operation = self.records.get_mut(&id).expect("active rebind record exists");
            operation.status = status.clone();
            self.finished.push(InputRebindFinished {
                rebind: InputRebind {
                    user: operation.slot.user(),
                    id,
                },
                slot: operation.slot.clone(),
                status,
                swapped_with: operation.swapped_with.clone(),
            });
        }
    }
}
