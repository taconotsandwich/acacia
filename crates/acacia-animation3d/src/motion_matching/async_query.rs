use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};

use acacia_core::{AssetId, Entity};
use serde::{Deserialize, Serialize};

use crate::graph::node::MotionMatchConfig;
use crate::motion_matching::database::{MotionDatabase, PoseFeature, TagMask, TrajectoryFeature};
use crate::motion_matching::query::{MotionMatchResult, query_database};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MotionMatchQueryKey {
    pub entity: Entity,
    pub database_id: AssetId,
    pub state_offset: u32,
}

/// Simulation-owned input of a query scheduled for the next query boundary.
/// The worker is disposable: this input can recompute the answer after rollback.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MotionMatchRequest {
    pub database_id: AssetId,
    pub pose: PoseFeature,
    pub trajectory: TrajectoryFeature,
    pub tag_mask: TagMask,
    pub config: MotionMatchConfig,
}

impl MotionMatchRequest {
    fn run(&self, database: &MotionDatabase) -> Option<MotionMatchResult> {
        query_database(
            database,
            &self.pose,
            &self.trajectory,
            self.tag_mask,
            &self.config,
        )
    }

    pub(crate) fn is_valid(&self) -> bool {
        self.database_id != AssetId::NIL
            && self
                .pose
                .joint_positions
                .iter()
                .chain(&self.pose.joint_velocities)
                .all(|value| value.is_finite())
            && self
                .trajectory
                .future_positions
                .iter()
                .chain(&self.trajectory.future_facings)
                .all(|value| value.is_finite())
            && [
                self.config.pose_weight,
                self.config.trajectory_weight,
                self.config.inertialize_duration,
                self.config.change_threshold,
            ]
            .iter()
            .all(|value| value.is_finite())
    }
}

#[derive(Default)]
pub struct MotionMatchAsyncQueries {
    slots: Mutex<HashMap<MotionMatchQueryKey, MotionMatchAsyncSlot>>,
}

impl acacia_core::Resource for MotionMatchAsyncQueries {}

impl MotionMatchAsyncQueries {
    pub fn cancel_entity(&self, entity: Entity) {
        self.slots
            .lock()
            .expect("motion match async query lock poisoned")
            .retain(|key, _| key.entity != entity);
    }

    /// Consume only at the scheduled simulation boundary. A late worker delays
    /// execution, not the animation decision. Obsolete/missing worker state is
    /// recomputed from the saved input. Never wait while holding the slot lock.
    pub fn complete(
        &self,
        key: MotionMatchQueryKey,
        database: &Arc<MotionDatabase>,
        request: &MotionMatchRequest,
    ) -> Option<MotionMatchResult> {
        let slot = self
            .slots
            .lock()
            .expect("motion match async query lock poisoned")
            .remove(&key);
        if let Some(slot) = slot {
            if crate::state_codec::identity(request).is_ok_and(|identity| slot.identity == identity)
                && Arc::ptr_eq(&slot.database, database)
            {
                return slot
                    .receiver
                    .recv()
                    .unwrap_or_else(|_| request.run(database));
            }
        }
        request.run(database)
    }

    pub fn request(
        &self,
        key: MotionMatchQueryKey,
        database: Arc<MotionDatabase>,
        request: &MotionMatchRequest,
    ) {
        let Ok(identity) = crate::state_codec::identity(request) else {
            return;
        };
        let mut slots = self
            .slots
            .lock()
            .expect("motion match async query lock poisoned");
        if slots
            .get(&key)
            .is_some_and(|slot| slot.identity == identity && Arc::ptr_eq(&slot.database, &database))
        {
            return;
        }
        let (tx, receiver) = mpsc::channel();
        let worker_database = database.clone();
        let worker_request = request.clone();
        std::thread::spawn(move || {
            let _ = tx.send(worker_request.run(&worker_database));
        });
        slots.insert(
            key,
            MotionMatchAsyncSlot {
                database,
                identity,
                receiver,
            },
        );
    }

    pub fn clear(&self) {
        self.slots
            .lock()
            .expect("motion match async query lock poisoned")
            .clear();
    }
}

struct MotionMatchAsyncSlot {
    database: Arc<MotionDatabase>,
    identity: u128,
    receiver: Receiver<Option<MotionMatchResult>>,
}

#[cfg(test)]
#[path = "../tests/motion_matching/async_query/mod.rs"]
mod tests;
