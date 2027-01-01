use acacia_core::Vector3;
use acacia_ecs::Resource;
use bitflags::bitflags;

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    #[non_exhaustive]
    pub struct PhysicsDebugFlags: u32 {
        const COLLIDER_SHAPES   = 1 << 0;
        const COLLIDER_BOUNDS   = 1 << 1;
        const CONTACT_POINTS    = 1 << 2;
        const CONTACT_NORMALS   = 1 << 3;
        const JOINT_ANCHORS     = 1 << 4;
        const JOINT_LIMITS      = 1 << 5;
        const CENTER_OF_MASS    = 1 << 6;
        const VELOCITY_VECTORS  = 1 << 7;
        const SLEEPING_STATE    = 1 << 8;
        const CHARACTER_SHAPE   = 1 << 9;
    }
}

#[derive(Clone)]
pub struct PhysicsDebugConfig {
    pub enabled: bool,
    pub flags: PhysicsDebugFlags,
}

impl Default for PhysicsDebugConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            flags: PhysicsDebugFlags::COLLIDER_SHAPES,
        }
    }
}

impl Resource for PhysicsDebugConfig {}

#[derive(Debug, Clone, PartialEq)]
pub enum DebugDrawCommand {
    Line {
        start: Vector3,
        end: Vector3,
        color: [f32; 4],
    },
    WireSphere {
        center: Vector3,
        radius: f32,
        color: [f32; 4],
    },
    WireCube {
        center: Vector3,
        half_extents: Vector3,
        color: [f32; 4],
    },
    WireCapsule {
        center: Vector3,
        half_height: f32,
        radius: f32,
        color: [f32; 4],
    },
    WireCylinder {
        center: Vector3,
        half_height: f32,
        radius: f32,
        color: [f32; 4],
    },
    WireCone {
        center: Vector3,
        half_height: f32,
        radius: f32,
        color: [f32; 4],
    },
    Ray {
        origin: Vector3,
        direction: Vector3,
        color: [f32; 4],
    },
}

#[derive(Default)]
pub struct DebugDrawBuffer {
    commands: Vec<DebugDrawCommand>,
}

impl DebugDrawBuffer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, cmd: DebugDrawCommand) {
        self.commands.push(cmd);
    }

    pub fn drain(&mut self) -> Vec<DebugDrawCommand> {
        let mut drained = Vec::with_capacity(self.commands.len());
        drained.append(&mut self.commands);
        drained
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    pub fn len(&self) -> usize {
        self.commands.len()
    }
}

impl Resource for DebugDrawBuffer {}

#[cfg(test)]
#[path = "../tests/resources/debug/mod.rs"]
mod tests;
