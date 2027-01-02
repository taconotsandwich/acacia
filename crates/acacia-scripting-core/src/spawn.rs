use acacia_core::{Entity, NodePose2D, NodePose3D};

/// A root pose in world space; rotations are radians (2D) or quaternion (3D).
/// Its layout is independent of the host's selected dimension packages.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpawnPlacement {
    /// The pose of a 2D root.
    D2(NodePose2D),
    /// The pose of a 3D root.
    D3(NodePose3D),
}

impl From<NodePose2D> for SpawnPlacement {
    fn from(pose: NodePose2D) -> Self {
        Self::D2(pose)
    }
}

impl From<NodePose3D> for SpawnPlacement {
    fn from(pose: NodePose3D) -> Self {
        Self::D3(pose)
    }
}

/// How a spawned or created node enters the world.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct SpawnOptions {
    /// The parent of the new root; `None` makes it a root of the world.
    pub parent: Option<Entity>,
    /// The world-space pose of the new root, in the root's own dimension.
    pub placement: Option<SpawnPlacement>,
    /// Keep the world-space pose when the root is attached to its parent.
    pub keep_world_pose: bool,
}

impl SpawnOptions {
    /// Attach the new root to `parent`.
    pub fn with_parent(mut self, parent: Entity) -> Self {
        self.parent = Some(parent);
        self
    }

    /// Place the new root at a world-space pose.
    pub fn with_placement(mut self, placement: impl Into<SpawnPlacement>) -> Self {
        self.placement = Some(placement.into());
        self
    }

    /// Keep the world-space pose when the root is attached to its parent.
    pub fn with_keep_world_pose(mut self, keep_world_pose: bool) -> Self {
        self.keep_world_pose = keep_world_pose;
        self
    }
}
