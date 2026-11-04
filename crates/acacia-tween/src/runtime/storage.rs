use super::{
    capture::CaptureEvent,
    playback::{Node, NodeTime, Playback},
};
use crate::TweenValue;

#[derive(Default)]
pub(super) struct Storage {
    pub nodes: Vec<Node>,
    pub completion_backup: Vec<(u64, f64, f64)>,
    pub activation_order: Vec<usize>,
    pub times: Vec<Option<NodeTime>>,
    pub capture_order: Vec<CaptureEvent>,
    pub ordered_writes: Vec<(usize, TweenValue, u32, usize)>,
}

pub(super) struct StoragePool {
    spare: Vec<Storage>,
    retained_nodes: usize,
    node_limit: usize,
    retained_bytes: usize,
    byte_limit: usize,
}

impl Storage {
    fn retained_bytes(&self) -> usize {
        self.nodes.capacity() * size_of::<Node>()
            + self.completion_backup.capacity() * size_of::<(u64, f64, f64)>()
            + self.activation_order.capacity() * size_of::<usize>()
            + self.times.capacity() * size_of::<Option<NodeTime>>()
            + self.capture_order.capacity() * size_of::<CaptureEvent>()
            + self.ordered_writes.capacity() * size_of::<(usize, TweenValue, u32, usize)>()
    }
}

impl StoragePool {
    pub fn new(roots: usize, nodes: usize) -> Self {
        Self {
            spare: Vec::with_capacity(roots),
            retained_nodes: 0,
            node_limit: nodes,
            retained_bytes: 0,
            // Normal provisioning per timeline node, allowing vector growth.
            // Large capture/write histories must fit this byte budget too.
            byte_limit: nodes.saturating_mul(
                2 * (size_of::<Node>()
                    + size_of::<(u64, f64, f64)>()
                    + size_of::<usize>()
                    + size_of::<Option<NodeTime>>()
                    + 2 * size_of::<CaptureEvent>()
                    + size_of::<(usize, TweenValue, u32, usize)>()),
            ),
        }
    }
    pub fn take(&mut self, count: usize) -> Storage {
        let Some(index) = self
            .spare
            .iter()
            .position(|storage| storage.nodes.capacity() >= count)
        else {
            return Storage::default();
        };
        let storage = self.spare.swap_remove(index);
        self.retained_nodes -= storage.nodes.capacity();
        self.retained_bytes -= storage.retained_bytes();
        self.update_measurements();
        storage
    }
    pub fn recycle(&mut self, playback: &mut Playback) {
        self.restore(Storage {
            nodes: std::mem::take(&mut playback.nodes),
            completion_backup: std::mem::take(&mut playback.completion_backup),
            activation_order: std::mem::take(&mut playback.activation_order),
            times: std::mem::take(&mut playback.times),
            capture_order: std::mem::take(&mut playback.capture_order),
            ordered_writes: std::mem::take(&mut playback.ordered_writes),
        });
    }
    pub fn restore(&mut self, mut storage: Storage) {
        let nodes = storage.nodes.capacity();
        let bytes = storage.retained_bytes();
        if self.spare.len() == self.spare.capacity()
            || nodes > self.node_limit - self.retained_nodes
            || bytes > self.byte_limit - self.retained_bytes
        {
            return;
        }
        // Release every target, delegate, curve and restoration value. Retained
        // handles and queued notifications own leases independently of buffers.
        storage.nodes.clear();
        storage.completion_backup.clear();
        storage.activation_order.clear();
        storage.times.clear();
        storage.capture_order.clear();
        storage.ordered_writes.clear();
        self.retained_nodes += nodes;
        self.retained_bytes += bytes;
        self.spare.push(storage);
        self.update_measurements();
    }
    pub fn trim(&mut self) {
        self.spare.clear();
        self.retained_nodes = 0;
        self.retained_bytes = 0;
        self.update_measurements();
    }
    fn update_measurements(&self) {
        #[cfg(feature = "measurement")]
        crate::measurement::count(|metrics| {
            metrics.retained_storage_bytes = self.retained_bytes as u64;
            metrics.retained_storage_limit_bytes = self.byte_limit as u64;
        });
    }
    #[cfg(any(feature = "measurement", feature = "profiler"))]
    pub fn report(&self) {
        self.update_measurements();
        #[cfg(feature = "profiler")]
        {
            acacia_profiler::scope::counter(
                "tween_spare_storage_bytes",
                self.retained_bytes as u64,
            );
            acacia_profiler::scope::counter(
                "tween_spare_storage_limit_bytes",
                self.byte_limit as u64,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_budget_counts_all_vectors_and_rejects_oversized_histories() {
        let mut pool = StoragePool::new(4, 16);
        let storage = Storage {
            nodes: Vec::with_capacity(2),
            completion_backup: Vec::with_capacity(4),
            activation_order: Vec::with_capacity(4),
            times: Vec::with_capacity(4),
            capture_order: Vec::with_capacity(8),
            ordered_writes: Vec::with_capacity(4),
        };
        let bytes = storage.retained_bytes();
        assert!(bytes > storage.nodes.capacity() * size_of::<Node>());
        pool.restore(storage);
        assert_eq!(pool.retained_bytes, bytes);
        let mut storage = pool.take(2);
        assert_eq!(pool.retained_bytes, 0);
        storage.ordered_writes.reserve(pool.byte_limit);
        pool.restore(storage);
        assert_eq!(pool.retained_bytes, 0);
        assert!(pool.spare.is_empty());
    }

    #[test]
    fn reset_trims_spare_storage_without_erasing_retained_results() {
        use crate::{TweenClip, TweenOutcome, TweenPlugin, runtime::TweenRuntime};
        let mut world = acacia_ecs::World::new();
        let clip = TweenClip::delay(1.).unwrap();
        let old = clip.play(&mut world).unwrap();
        old.kill(&mut world).unwrap();
        TweenPlugin::drain_callbacks(&mut world);
        assert!(
            world
                .get_resource::<TweenRuntime>()
                .unwrap()
                .storage
                .retained_bytes
                > 0
        );
        let active = clip.play(&mut world).unwrap();
        TweenPlugin::reset(&mut world);
        assert_eq!(
            world
                .get_resource::<TweenRuntime>()
                .unwrap()
                .storage
                .retained_bytes,
            0
        );
        assert_eq!(
            old.get_snapshot(&world).unwrap().result.unwrap().outcome,
            TweenOutcome::Killed
        );
        assert_eq!(
            active.get_snapshot(&world).unwrap().result.unwrap().outcome,
            TweenOutcome::SessionReset
        );
        clip.play(&mut world).unwrap().complete(&mut world).unwrap();
        TweenPlugin::drain_callbacks(&mut world);
        assert!(
            world
                .get_resource::<TweenRuntime>()
                .unwrap()
                .storage
                .retained_bytes
                > 0
        );
    }

    #[test]
    fn recycled_storage_releases_captures_while_old_results_remain_retained() {
        use crate::{TweenClip, TweenOutcome, TweenPlugin};
        use std::{future::Future, sync::Arc};
        let mut world = acacia_ecs::World::new();
        let captured = Arc::new(42);
        let weak = Arc::downgrade(&captured);
        let clip = TweenClip::delay(1.)
            .unwrap()
            .append(TweenClip::callback(move |_| {
                std::hint::black_box(&captured);
            }))
            .unwrap();
        let old = clip.play(&mut world).unwrap();
        let mut wait = old.wait_async(&mut world, None).unwrap();
        drop(clip);
        old.kill(&mut world).unwrap();
        TweenPlugin::drain_callbacks(&mut world);
        assert!(weak.upgrade().is_none());
        for _ in 0..32 {
            let next = TweenClip::delay(2.).unwrap().play(&mut world).unwrap();
            assert_ne!(old.id(), next.id());
            assert_eq!(
                old.get_snapshot(&world).unwrap().result.unwrap().outcome,
                TweenOutcome::Killed
            );
            next.kill(&mut world).unwrap();
            TweenPlugin::drain_callbacks(&mut world);
        }
        drop(world);
        let std::task::Poll::Ready(result) = std::pin::Pin::new(&mut wait)
            .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
        else {
            panic!("the killed playback settled its wait");
        };
        assert_eq!(result.outcome, TweenOutcome::Killed);
    }
}
