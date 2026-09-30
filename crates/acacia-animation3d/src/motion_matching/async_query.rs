use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::panic::{RefUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread;

use acacia_core::{AssetId, Entity};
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
#[derive(Default)]
pub struct MotionMatchAsyncQueries {
    slots: Mutex<MotionMatchAsyncSlots>,
    /// Started by the first request.
    workers: OnceLock<MotionMatchWorkers>,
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
        slot.filter(|slot| {
            crate::state_codec::identity(request).is_ok_and(|identity| slot.identity == identity)
                && Arc::ptr_eq(&slot.database, database)
        })
        .and_then(|slot| slot.receiver.try_recv().ok())
        .unwrap_or_else(|| request.run(database))
    }

    pub fn request(
        &self,
        key: MotionMatchQueryKey,
        database: Arc<MotionDatabase>,
        request: &MotionMatchRequest,
    ) {
        let workers = self.workers.get_or_init(MotionMatchWorkers::start);
        if workers.count == 0 {
            return;
        }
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
        let cancelled = Arc::new(AtomicBool::new(false));
        let (reply, receiver) = mpsc::channel();
        // A job the queue refuses drops its reply sender, so `complete` runs
        // the request itself.
        let _ = workers.jobs.send(MotionMatchJob {
            cancelled: cancelled.clone(),
            database: database.clone(),
            request: request.clone(),
            reply,
        });
        slots.insert(
            key,
            MotionMatchAsyncSlot {
                database,
                identity,
                receiver,
                cancelled,
            },
        );
    }

    pub fn clear(&self) {
        self.lock_slots().clear();
    }

    #[cfg(test)]
    pub(crate) fn worker_count(&self) -> usize {
        self.workers.get().map_or(0, |workers| workers.count)
    }

    #[cfg(test)]
    pub(crate) fn has_slot(&self, key: MotionMatchQueryKey) -> bool {
        self.lock_slots().contains_key(&key)
    }

    fn lock_slots(&self) -> MutexGuard<'_, MotionMatchAsyncSlots> {
        self.slots
            .lock()
            .expect("motion match async query lock poisoned")
    }
}

/// Worker threads that end once the job sender drops with its resource.
struct MotionMatchWorkers {
    jobs: Sender<MotionMatchJob>,
    /// Workers that started. Zero leaves every query to `complete`.
    count: usize,
}

impl MotionMatchWorkers {
    fn start() -> Self {
        let wanted = thread::available_parallelism()
            .map_or(1, NonZeroUsize::get)
            .saturating_sub(1)
            .clamp(1, MAX_WORKERS);
        let (jobs, queue) = mpsc::channel();
        let queue = Arc::new(Mutex::new(queue));
        let count = (0..wanted)
            .filter(|index| {
                let queue = queue.clone();
                thread::Builder::new()
                    .name(format!("acacia-animation3d-motion-match-{index}"))
                    .spawn(move || work(&queue, MotionMatchRequest::run))
                    .is_ok()
            })
            .count();
        Self { jobs, count }
    }
}

struct MotionMatchJob {
    cancelled: Arc<AtomicBool>,
    database: Arc<MotionDatabase>,
    request: MotionMatchRequest,
    reply: Sender<Option<MotionMatchResult>>,
}

/// Answer queued jobs until the queue closes, skipping cancelled ones.
/// Returns how many it answered.
fn work(
    queue: &Mutex<Receiver<MotionMatchJob>>,
    run: impl Fn(&MotionMatchRequest, &MotionDatabase) -> Option<MotionMatchResult> + RefUnwindSafe,
) -> usize {
    let mut answered = 0;
    // The lock is held while waiting for a job, never while answering one.
    while let Ok(Ok(job)) = queue.lock().map(|queue| queue.recv()) {
        if !job.cancelled.load(Ordering::Relaxed) {
            match catch_unwind(|| run(&job.request, &job.database)) {
                Ok(result) => {
                    let _ = job.reply.send(result);
                    answered += 1;
                }
                Err(_) => {
                    // Drop this reply, not the worker. Complete recomputes the same request;
                    // a failed query must never masquerade as a successful "no match".
                    tracing::error!(
                        database = %job.request.database_id,
                        "motion match worker query panicked; retaining worker capacity"
                    );
                }
            }
        }
    }
    answered
}

struct MotionMatchAsyncSlot {
    database: Arc<MotionDatabase>,
    identity: u128,
    receiver: Receiver<Option<MotionMatchResult>>,
    cancelled: Arc<AtomicBool>,
}

impl Drop for MotionMatchAsyncSlot {
    /// Nothing reads a dropped slot's answer, so a worker skips its job.
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
#[path = "../tests/motion_matching/async_query/mod.rs"]
mod tests;
