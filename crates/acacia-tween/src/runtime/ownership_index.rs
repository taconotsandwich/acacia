use super::{
    playback::{NodeContent, Playback},
    target::ResolvedTarget,
};
use crate::id::SlotId;
use hashbrown::{HashMap, HashSet};

type Key = (u64, u64);
type Writer = (SlotId, usize);

#[derive(Default)]
pub(super) struct OwnershipIndex {
    buckets: HashMap<Key, Bucket>,
}

#[derive(Default)]
struct Bucket {
    reservations: usize,
    active: HashSet<Writer>,
}

impl OwnershipIndex {
    pub(super) fn insert(&mut self, _id: SlotId, playback: &Playback) {
        for value in &playback.nodes {
            if let NodeContent::Leaf { target, .. } = &value.content {
                for key in target.ownership_keys() {
                    let bucket = self.buckets.entry(key).or_default();
                    bucket.reservations += 1;
                    // Every admitted leaf may become active. Provision that high
                    // water mark here; activation itself cannot allocate.
                    bucket
                        .active
                        .reserve(bucket.reservations - bucket.active.len());
                }
            }
        }
    }

    pub(super) fn remove(&mut self, id: SlotId, playback: &Playback) {
        for (node, value) in playback.nodes.iter().enumerate() {
            if let NodeContent::Leaf { target, .. } = &value.content {
                for key in target.ownership_keys() {
                    if let Some(bucket) = self.buckets.get_mut(&key) {
                        bucket.active.remove(&(id, node));
                        bucket.reservations -= 1;
                        if bucket.reservations == 0 {
                            self.buckets.remove(&key);
                        }
                    }
                }
            }
        }
    }

    pub(super) fn activate(&mut self, id: SlotId, node: usize, target: &ResolvedTarget) {
        for key in target.ownership_keys() {
            self.buckets
                .get_mut(&key)
                .expect("admitted ownership region")
                .active
                .insert((id, node));
        }
    }

    pub(super) fn release(&mut self, id: SlotId, playback: &Playback) {
        for (node, value) in playback.nodes.iter().enumerate() {
            if let NodeContent::Leaf { target, .. } = &value.content {
                for key in target.ownership_keys() {
                    if let Some(bucket) = self.buckets.get_mut(&key) {
                        bucket.active.remove(&(id, node));
                    }
                }
            }
        }
    }

    pub(super) fn candidates<'a>(
        &'a self,
        target: &ResolvedTarget,
    ) -> impl Iterator<Item = Writer> + 'a {
        target.ownership_keys().flat_map(|key| {
            self.buckets
                .get(&key)
                .into_iter()
                .flat_map(|bucket| bucket.active.iter().copied())
        })
    }
}

#[cfg(all(test, feature = "dimension-3d"))]
mod tests {
    use crate::{TweenClip, TweenPlugin, TweenTarget};
    use acacia_ecs::{World, transform3d::LocalTransform3D};

    #[test]
    fn retirement_releases_buckets_across_entity_and_slot_reuse() {
        let mut world = World::new();
        world.register_component::<LocalTransform3D>("Transform");
        TweenPlugin::initialize(&mut world, 2).unwrap();
        for _ in 0..128 {
            let entity = world.spawn();
            world.add_component(entity, LocalTransform3D::default());
            let handle = TweenClip::to(
                TweenTarget::local_position_3d(entity).unwrap(),
                glam::Vec3::X,
                1.,
                Default::default(),
            )
            .unwrap()
            .play(&mut world)
            .unwrap();
            handle.kill(&mut world).unwrap();
            TweenPlugin::drain_callbacks(&mut world);
            assert!(
                world
                    .get_resource::<super::super::TweenRuntime>()
                    .unwrap()
                    .ownership
                    .buckets
                    .is_empty()
            );
            world.despawn(entity);
        }
    }
}
