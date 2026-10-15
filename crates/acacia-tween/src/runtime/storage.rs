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
}
impl StoragePool {
    pub fn new(roots: usize, nodes: usize) -> Self {
        Self {
            spare: Vec::with_capacity(roots),
            retained_nodes: 0,
            node_limit: nodes,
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
        if self.spare.len() == self.spare.capacity()
            || nodes > self.node_limit - self.retained_nodes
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
        self.spare.push(storage);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn recycled_storage_releases_captures_while_old_results_remain_retained() {
        use crate::{TweenClip, TweenOutcome, TweenPlugin};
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
        drop(clip);
        old.kill(&mut world).unwrap();
        TweenPlugin::drain_callbacks(&mut world);
        assert!(weak.upgrade().is_none());
        for _ in 0..32 {
            let next = TweenClip::delay(2.).unwrap().play(&mut world).unwrap();
            assert_ne!(old.id(), next.id());
            assert_eq!(
                old.get_snapshot().unwrap().result.unwrap().outcome,
                TweenOutcome::Killed
            );
            next.kill(&mut world).unwrap();
            TweenPlugin::drain_callbacks(&mut world);
        }
        drop(world);
        assert_eq!(
            old.get_snapshot().unwrap().result.unwrap().outcome,
            TweenOutcome::Killed
        );
    }
}
