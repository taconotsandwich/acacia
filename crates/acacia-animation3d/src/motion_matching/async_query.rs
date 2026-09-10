use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

use acacia_core::{AssetId, Entity};

use crate::graph::node::MotionMatchConfig;
use crate::motion_matching::database::{MotionDatabase, PoseFeature, TagMask, TrajectoryFeature};
use crate::motion_matching::query::{MotionMatchResult, query_database};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MotionMatchQueryKey {
    pub entity: Entity,
    pub database_id: AssetId,
    pub state_offset: u32,
}

#[derive(Default)]
pub struct MotionMatchAsyncQueries {
    slots: Mutex<HashMap<MotionMatchQueryKey, MotionMatchAsyncSlot>>,
}

impl acacia_core::Resource for MotionMatchAsyncQueries {}

impl MotionMatchAsyncQueries {
    /// Drop only this controller's outstanding work. A late completion has no
    /// receiver and cannot be published into the restored simulation history.
    pub fn cancel_entity(&self, entity: Entity) {
        self.slots
            .lock()
            .expect("motion match async query lock poisoned")
            .retain(|key, _| key.entity != entity);
    }

    pub fn poll_completed(&self, key: MotionMatchQueryKey) -> Option<MotionMatchResult> {
        let mut slots = self
            .slots
            .lock()
            .expect("motion match async query lock poisoned");
        let slot = slots.get_mut(&key)?;
        slot.poll();
        slot.completed.take().flatten()
    }

    pub fn request(
        &self,
        key: MotionMatchQueryKey,
        database: Arc<MotionDatabase>,
        pose: PoseFeature,
        trajectory: TrajectoryFeature,
        tag_mask: TagMask,
        config: MotionMatchConfig,
    ) {
        let mut slots = self
            .slots
            .lock()
            .expect("motion match async query lock poisoned");
        let slot = slots.entry(key).or_default();
        slot.poll();
        if slot.receiver.is_some() {
            return;
        }

        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = query_database(&database, &pose, &trajectory, tag_mask, &config);
            let _ = tx.send(result);
        });
        slot.receiver = Some(rx);
    }

    pub fn clear(&self) {
        self.slots
            .lock()
            .expect("motion match async query lock poisoned")
            .clear();
    }
}

#[derive(Default)]
struct MotionMatchAsyncSlot {
    receiver: Option<Receiver<Option<MotionMatchResult>>>,
    completed: Option<Option<MotionMatchResult>>,
}

impl MotionMatchAsyncSlot {
    fn poll(&mut self) {
        let Some(receiver) = &self.receiver else {
            return;
        };
        match receiver.try_recv() {
            Ok(result) => {
                self.completed = Some(result);
                self.receiver = None;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.completed = Some(None);
                self.receiver = None;
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/motion_matching/async_query/mod.rs"]
mod tests;
