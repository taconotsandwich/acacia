use acacia_core::Entity;

/// A root pose in world space; rotations are radians (2D) or xyzw (3D).
/// Its layout is independent of the host's selected dimension packages.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpawnPlacement {
    D2 {
        position: [f32; 2],
        rotation: f32,
        scale: [f32; 2],
    },
    D3 {
        position: [f32; 3],
        rotation: [f32; 4],
        scale: [f32; 3],
    },
}

/// Placement and parent captured with a deferred node-asset spawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpawnOptions {
    pub parent: Option<Entity>,
    pub placement: Option<SpawnPlacement>,
    pub keep_world_pose: bool,
}
