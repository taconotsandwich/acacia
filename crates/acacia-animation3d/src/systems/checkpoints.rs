//! 3D animation checkpoint capture and restore hook registered in
//! [`acacia_animation_core::CheckpointDomains`].

use acacia_animation_core::CapturedCheckpoint;
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_loader::Handle;

use super::AnimationSnapshot;
use crate::components::{Animator3D, SkeletonRef};
use crate::graph::node::AnimationGraph3D;
use crate::skeleton::Skeleton3D;

struct Captured3D {
    snapshot: AnimationSnapshot,
    // The snapshot pins sampled dependencies; these retain its primary assets.
    _graph: Handle<AnimationGraph3D>,
    _skeleton: Handle<Skeleton3D>,
}

impl CapturedCheckpoint for Captured3D {
    fn restore(&mut self, world: &mut World) -> Result<(), String> {
        self.snapshot.restore(world).map_err(|error| error.to_string())
    }
}

pub(crate) fn capture_3d(world: &World, entity: Entity) -> Result<Box<dyn CapturedCheckpoint>, String> {
    let snapshot = AnimationSnapshot::capture(world, entity).map_err(|error| error.to_string())?;
    let graph = world
        .get_component::<Animator3D>(entity)
        .ok_or("animator was removed")?
        .graph_instance
        .graph
        .clone();
    let skeleton = world
        .get_component::<SkeletonRef>(entity)
        .ok_or("skeleton was removed")?
        .skeleton
        .clone();
    Ok(Box::new(Captured3D {
        snapshot,
        _graph: graph,
        _skeleton: skeleton,
    }))
}
