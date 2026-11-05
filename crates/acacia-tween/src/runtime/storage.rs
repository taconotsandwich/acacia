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

fn reclaim<A: smallvec::Array>(list: &mut smallvec::SmallVec<A>) -> Vec<A::Item> {
    let mut list = std::mem::take(list);
    list.clear();
    list.into_vec()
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
        if count <= 1 {
            return Storage::default();
        }
        let Some(index) = self
            .spare
            .iter()
            .position(|storage| storage.nodes.capacity() >= count)
        else {
            return Storage::default();
        };
        self.remove(index)
    }
    /// The node list of the storage returned last, for a sequence that does not
    /// know its size yet. `take_group` collects the rest of it when that plays.
    pub fn take_nodes(&mut self) -> Vec<Node> {
        let Some(storage) = self.spare.last_mut() else {
            return Vec::new();
        };
        let nodes = std::mem::take(&mut storage.nodes);
        self.retained_nodes -= nodes.capacity();
        self.retained_bytes -= nodes.capacity() * size_of::<Node>();
        self.update_measurements();
        nodes
    }
    pub fn take_group(&mut self) -> Storage {
        match self.spare.len().checked_sub(1) {
            Some(last) => self.remove(last),
            None => Storage::default(),
        }
    }
    fn remove(&mut self, index: usize) -> Storage {
        let storage = self.spare.swap_remove(index);
        self.retained_nodes -= storage.nodes.capacity();
        self.retained_bytes -= storage.retained_bytes();
        self.update_measurements();
        storage
    }
    pub fn recycle(&mut self, playback: &mut Playback) {
        // One-node playbacks keep everything inline, with nothing to hand back.
        if !playback.nodes.spilled() {
            return;
        }
        self.restore(Storage {
            nodes: reclaim(&mut playback.nodes),
            completion_backup: reclaim(&mut playback.completion_backup),
            activation_order: reclaim(&mut playback.activation_order),
            times: reclaim(&mut playback.times),
            capture_order: reclaim(&mut playback.capture_order),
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
        // Release every target, delegate, curve and restoration value. Waits and
        // queued notifications own leases independently of buffers.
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
    fn reset_trims_spare_storage_without_erasing_settled_waits() {
        use crate::{
            TweenClip, TweenOutcome, TweenPlugin, handle::tests::settled, runtime::TweenRuntime,
        };
        let mut world = acacia_ecs::World::new();
        let clip = TweenClip::delay(1.)
            .unwrap()
            .append(TweenClip::delay(1.).unwrap())
            .unwrap();
        let old = clip.play(&mut world).unwrap();
        let mut old_wait = old.wait_async(&mut world, None).unwrap();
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
        let mut active_wait = active.wait_async(&mut world, None).unwrap();
        TweenPlugin::reset(&mut world);
        assert_eq!(
            world
                .get_resource::<TweenRuntime>()
                .unwrap()
                .storage
                .retained_bytes,
            0
        );
        assert_eq!(settled(&mut old_wait).outcome, TweenOutcome::Killed);
        assert_eq!(
            settled(&mut active_wait).outcome,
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
    fn recycled_storage_releases_captures_while_old_waits_stay_settled() {
        use crate::{TweenClip, TweenOutcome, TweenPlugin, handle::tests::settled};
        use std::sync::Arc;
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
            assert_eq!(settled(&mut wait).outcome, TweenOutcome::Killed);
            next.kill(&mut world).unwrap();
            TweenPlugin::drain_callbacks(&mut world);
        }
        drop(world);
        assert_eq!(settled(&mut wait).outcome, TweenOutcome::Killed);
    }
}
