use acacia_ecs::Resource;
use bitflags::bitflags;
use glam::Vec3;

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct PhysicsDebugFlags3D: u32 {
        const COLLIDER_SHAPES   = 1 << 0;
        const COLLIDER_AABBS    = 1 << 1;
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

pub struct PhysicsDebugConfig3D {
    pub enabled: bool,
    pub flags: PhysicsDebugFlags3D,
}

impl Default for PhysicsDebugConfig3D {
    fn default() -> Self {
        Self {
            enabled: false,
            flags: PhysicsDebugFlags3D::COLLIDER_SHAPES,
        }
    }
}

impl Resource for PhysicsDebugConfig3D {}

#[derive(Debug, Clone, PartialEq)]
pub enum DebugDrawCommand3D {
    Line {
        start: Vec3,
        end: Vec3,
        color: [f32; 4],
    },
    WireSphere {
        center: Vec3,
        radius: f32,
        color: [f32; 4],
    },
    WireCube {
        center: Vec3,
        half_extents: Vec3,
        color: [f32; 4],
    },
    WireCapsule {
        center: Vec3,
        half_height: f32,
        radius: f32,
        color: [f32; 4],
    },
    WireCylinder {
        center: Vec3,
        half_height: f32,
        radius: f32,
        color: [f32; 4],
    },
    WireCone {
        center: Vec3,
        half_height: f32,
        radius: f32,
        color: [f32; 4],
    },
    Ray {
        origin: Vec3,
        direction: Vec3,
        color: [f32; 4],
    },
}

#[derive(Default)]
pub struct DebugDrawBuffer3D {
    commands: Vec<DebugDrawCommand3D>,
}

impl DebugDrawBuffer3D {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, cmd: DebugDrawCommand3D) {
        self.commands.push(cmd);
    }

    pub fn drain(&mut self) -> Vec<DebugDrawCommand3D> {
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

impl Resource for DebugDrawBuffer3D {}

#[cfg(test)]
#[path = "../tests/resources/debug/mod.rs"]
mod tests;
