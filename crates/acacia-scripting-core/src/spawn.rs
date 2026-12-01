use acacia_core::{Entity, NodePose2D, NodePose3D};

/// A root pose in world space; rotations are radians (2D) or quaternion (3D).
/// Its layout is independent of the host's selected dimension packages.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpawnPlacement {
    D2(NodePose2D),
    D3(NodePose3D),
}

/// Placement and parent captured with a deferred node-asset spawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpawnOptions {
    pub parent: Option<Entity>,
    pub placement: Option<SpawnPlacement>,
    pub keep_world_pose: bool,
}
