use crate::InputUser;
use crate::hash::HashMap;
use crate::rebind::{InputBindingSlot, RebindStatus};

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
    #[doc(hidden)]
    pub fn from_raw(user: InputUser, id: u64) -> Self {
        Self { user, id }
    }
}

#[derive(Debug, Clone, Default)]
pub struct InputRebindOptions {
    pub cancel_with: Option<String>,
    pub timeout: std::time::Duration,
    pub conflicts: super::InputConflictPolicy,
}

#[derive(Debug, Clone)]
pub struct InputRebindFinished {
    pub rebind: InputRebind,
    pub slot: InputBindingSlot,
    pub status: RebindStatus,
    pub swapped_with: Option<InputBindingSlot>,
}

impl acacia_ecs::Event for InputRebindFinished {}

#[derive(Debug, Clone)]
pub(crate) struct RebindOperation {
    pub conflicts: super::InputConflictPolicy,
    pub slot: InputBindingSlot,
    pub status: RebindStatus,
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

    pub fn begin(
        &mut self,
        slot: InputBindingSlot,
        conflicts: super::InputConflictPolicy,
    ) -> InputRebind {
        self.finish(RebindStatus::Canceled);
        self.next_id = self
            .next_id
            .checked_add(1)
            .expect("rebind handles exhausted");
        let handle = InputRebind {
            user: slot.user(),
            id: self.next_id,
        };
        self.records.insert(
            handle.id,
            RebindOperation {
                slot,
                status: RebindStatus::Listening,
                conflicts,
                swapped_with: None,
            },
        );
        self.active = Some(handle.id);
        handle
    }

    pub fn finish(&mut self, status: RebindStatus) {
        if matches!(status, RebindStatus::Listening) {
            return;
        }
        if let Some(id) = self.active.take() {
            let operation = self
                .records
                .get_mut(&id)
                .expect("active rebind record exists");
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
