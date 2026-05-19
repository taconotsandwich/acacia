use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

use acacia_core::{AssetId, Entity};

use crate::graph::node::MotionMatchConfig;
use crate::motion_matching::database::{MotionDatabase, PoseFeature, TagMask, TrajectoryFeature};
use crate::motion_matching::query::{query_database, MotionMatchResult};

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
mod tests {
    use super::*;
    use crate::graph::node::MotionMatchConfig;
    use std::time::Duration;

    fn test_config() -> MotionMatchConfig {
        MotionMatchConfig {
            pose_weight: 1.0,
            trajectory_weight: 1.0,
            query_rate: 1,
            inertialize_duration: 0.1,
            change_threshold: 0.0,
            async_queries: true,
        }
    }

    fn test_database(clip_id: AssetId) -> MotionDatabase {
        MotionDatabase {
            skeleton_id: AssetId::NIL,
            clip_ids: vec![clip_id],
            pose_features: vec![PoseFeature::default()],
            trajectory_features: vec![TrajectoryFeature::default()],
            clip_indices: vec![0],
            clip_times: vec![0.25],
            tags: vec![0],
            tag_names: Vec::new(),
            sample_rate: 30.0,
            frame_count: 1,
        }
    }

    #[test]
    fn async_query_completes_without_blocking_caller() {
        let queries = MotionMatchAsyncQueries::default();
        let key = MotionMatchQueryKey {
            entity: Entity::new(1, 1),
            database_id: AssetId::new(),
            state_offset: 12,
        };
        queries.request(
            key,
            Arc::new(test_database(AssetId::new())),
            PoseFeature::default(),
            TrajectoryFeature::default(),
            0,
            test_config(),
        );

        let mut result = None;
        for _ in 0..50 {
            result = queries.poll_completed(key);
            if result.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }

        let result = result.expect("async motion match query should complete");
        assert_eq!(result.clip_index, 0);
        assert!((result.time - 0.25).abs() < 1e-6);
    }
}
