use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use acacia_core::{AssetId, Entity, JobHandle, JobPanicked, WorkerPool};
use serde::{Deserialize, Serialize};

use crate::graph::node::MotionMatchConfig;
use crate::motion_matching::database::{MotionDatabase, TagMask};
use crate::motion_matching::query::{MotionMatchResult, query_database};

/// Most worker threads one [`MotionMatchAsyncQueries`] starts.
const MAX_WORKERS: usize = 4;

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
    /// Query features encoded with the database's schema.
    pub query: Vec<f32>,
    pub tag_mask: TagMask,
    pub config: MotionMatchConfig,
}

impl MotionMatchRequest {
    fn run(&self, database: &MotionDatabase) -> Option<MotionMatchResult> {
        query_database(database, &self.query, self.tag_mask, &self.config)
    }

    pub(crate) fn is_valid(&self) -> bool {
        self.database_id != AssetId::NIL
            && !self.query.is_empty()
            && self.query.iter().all(|value| value.is_finite())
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

type MotionMatchAsyncSlots = HashMap<MotionMatchQueryKey, MotionMatchAsyncSlot>;

/// Answers queries between the boundary that requests them and the one that
/// consumes them, on a few worker threads shared by every animator.
pub struct MotionMatchAsyncQueries {
    slots: Mutex<MotionMatchAsyncSlots>,
    workers: WorkerPool,
}

impl Default for MotionMatchAsyncQueries {
    fn default() -> Self {
        Self {
            slots: Mutex::default(),
            workers: WorkerPool::new("acacia-animation3d-motion-match", MAX_WORKERS),
        }
    }
}

impl acacia_core::Resource for MotionMatchAsyncQueries {}

impl MotionMatchAsyncQueries {
    pub fn cancel_entity(&self, entity: Entity) {
        self.lock_slots().retain(|key, _| key.entity != entity);
    }

    /// Drop the slots of all `entities` in one pass over the slots.
    pub(crate) fn cancel_entities(&self, mut entities: Vec<Entity>) {
        if entities.is_empty() {
            return;
        }
        entities.sort_unstable();
        self.lock_slots()
            .retain(|key, _| entities.binary_search(&key.entity).is_err());
    }

    /// Consume only at the scheduled simulation boundary. The answer is a pure
    /// function of the request and database, so a worker that has not answered
    /// yet is never waited for: the request runs here instead, and the decision
    /// never depends on worker timing. Obsolete/missing worker state is
    /// recomputed from the saved input too.
    pub fn complete(
        &self,
        key: MotionMatchQueryKey,
        database: &Arc<MotionDatabase>,
        request: &MotionMatchRequest,
    ) -> Option<MotionMatchResult> {
        let slot = self.lock_slots().remove(&key);
        let answered = slot
            .filter(|slot| {
                crate::state_codec::identity(request).is_ok_and(|identity| slot.identity == identity)
                    && Arc::ptr_eq(&slot.database, database)
            })
            .and_then(|slot| slot.job.is_finished().then(|| slot.job.wait()));
        match answered {
            Some(Ok(result)) => result,
            // A failed query must never pass for a successful "no match".
            Some(Err(JobPanicked)) => {
                tracing::error!(
                    database = %request.database_id,
                    "motion match worker query panicked; answering it here"
                );
                request.run(database)
            }
            None => request.run(database),
        }
    }

    pub fn request(&self, key: MotionMatchQueryKey, database: Arc<MotionDatabase>, request: &MotionMatchRequest) {
        let Ok(identity) = crate::state_codec::identity(request) else {
            return;
        };
        let mut slots = self.lock_slots();
        if slots
            .get(&key)
            .is_some_and(|slot| slot.identity == identity && Arc::ptr_eq(&slot.database, &database))
        {
            return;
        }
        let job = {
            let (database, request) = (database.clone(), request.clone());
            self.workers.spawn(move || request.run(&database))
        };
        // With no worker thread, `complete` runs the request itself.
        let Some(job) = job else {
            return;
        };
        slots.insert(
            key,
            MotionMatchAsyncSlot {
                database,
                identity,
                job,
            },
        );
    }

    pub fn clear(&self) {
        self.lock_slots().clear();
    }

    #[cfg(test)]
    pub(crate) fn has_slot(&self, key: MotionMatchQueryKey) -> bool {
        self.lock_slots().contains_key(&key)
    }

    fn lock_slots(&self) -> MutexGuard<'_, MotionMatchAsyncSlots> {
        self.slots.lock().expect("motion match async query lock poisoned")
    }
}

/// A dropped slot drops its job handle, so a worker skips a job whose answer
/// nothing reads.
struct MotionMatchAsyncSlot {
    database: Arc<MotionDatabase>,
    identity: u128,
    job: JobHandle<Option<MotionMatchResult>>,
}

#[cfg(test)]
#[path = "../tests/motion_matching/async_query/mod.rs"]
mod tests;
