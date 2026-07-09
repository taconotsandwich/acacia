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
        drained.extend(self.commands.drain(..));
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
mod tests {
    use super::*;

    #[test]
    fn flags_combine() {
        let flags = PhysicsDebugFlags3D::COLLIDER_SHAPES | PhysicsDebugFlags3D::CONTACT_POINTS;
        assert!(flags.contains(PhysicsDebugFlags3D::COLLIDER_SHAPES));
        assert!(flags.contains(PhysicsDebugFlags3D::CONTACT_POINTS));
        assert!(!flags.contains(PhysicsDebugFlags3D::JOINT_ANCHORS));
    }

    #[test]
    fn flags_intersect() {
        let a = PhysicsDebugFlags3D::COLLIDER_SHAPES | PhysicsDebugFlags3D::CONTACT_POINTS;
        let b = PhysicsDebugFlags3D::CONTACT_POINTS | PhysicsDebugFlags3D::JOINT_ANCHORS;
        let intersection = a & b;
        assert!(intersection.contains(PhysicsDebugFlags3D::CONTACT_POINTS));
        assert!(!intersection.contains(PhysicsDebugFlags3D::COLLIDER_SHAPES));
        assert!(!intersection.contains(PhysicsDebugFlags3D::JOINT_ANCHORS));
    }

    #[test]
    fn flags_contains() {
        let flags = PhysicsDebugFlags3D::all();
        assert!(flags.contains(PhysicsDebugFlags3D::COLLIDER_SHAPES));
        assert!(flags.contains(PhysicsDebugFlags3D::CHARACTER_SHAPE));
        assert!(flags.contains(PhysicsDebugFlags3D::VELOCITY_VECTORS));
    }

    #[test]
    fn flags_from_bits_truncate() {
        let flags = PhysicsDebugFlags3D::from_bits_truncate(0b11);
        assert!(flags.contains(PhysicsDebugFlags3D::COLLIDER_SHAPES));
        assert!(flags.contains(PhysicsDebugFlags3D::COLLIDER_AABBS));
        assert!(!flags.contains(PhysicsDebugFlags3D::CONTACT_POINTS));
    }

    #[test]
    fn buffer_push_and_drain() {
        let mut buffer = DebugDrawBuffer3D::new();
        buffer.commands.reserve(4);
        let capacity = buffer.commands.capacity();
        assert!(buffer.is_empty());
        assert_eq!(buffer.len(), 0);

        buffer.push(DebugDrawCommand3D::Line {
            start: Vec3::ZERO,
            end: Vec3::ONE,
            color: [1.0, 0.0, 0.0, 1.0],
        });
        buffer.push(DebugDrawCommand3D::WireSphere {
            center: Vec3::ZERO,
            radius: 1.0,
            color: [0.0, 1.0, 0.0, 1.0],
        });

        assert!(!buffer.is_empty());
        assert_eq!(buffer.len(), 2);

        let commands = buffer.drain();
        assert_eq!(commands.len(), 2);
        assert!(buffer.is_empty());
        assert_eq!(buffer.len(), 0);
        assert_eq!(buffer.commands.capacity(), capacity);
    }

    #[test]
    fn buffer_drain_returns_empty_when_empty() {
        let mut buffer = DebugDrawBuffer3D::new();
        let commands = buffer.drain();
        assert!(commands.is_empty());
    }

    #[test]
    fn config_defaults() {
        let config = PhysicsDebugConfig3D::default();
        assert!(!config.enabled);
        assert_eq!(config.flags, PhysicsDebugFlags3D::COLLIDER_SHAPES);
    }
}
