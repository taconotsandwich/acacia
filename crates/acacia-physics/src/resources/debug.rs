use acacia_ecs::Resource;
use bitflags::bitflags;
use glam::Vec3;

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct PhysicsDebugFlags: u32 {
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

impl Resource for DebugDrawBuffer {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_combine() {
        let flags = PhysicsDebugFlags::COLLIDER_SHAPES | PhysicsDebugFlags::CONTACT_POINTS;
        assert!(flags.contains(PhysicsDebugFlags::COLLIDER_SHAPES));
        assert!(flags.contains(PhysicsDebugFlags::CONTACT_POINTS));
        assert!(!flags.contains(PhysicsDebugFlags::JOINT_ANCHORS));
    }

    #[test]
    fn flags_intersect() {
        let a = PhysicsDebugFlags::COLLIDER_SHAPES | PhysicsDebugFlags::CONTACT_POINTS;
        let b = PhysicsDebugFlags::CONTACT_POINTS | PhysicsDebugFlags::JOINT_ANCHORS;
        let intersection = a & b;
        assert!(intersection.contains(PhysicsDebugFlags::CONTACT_POINTS));
        assert!(!intersection.contains(PhysicsDebugFlags::COLLIDER_SHAPES));
        assert!(!intersection.contains(PhysicsDebugFlags::JOINT_ANCHORS));
    }

    #[test]
    fn flags_contains() {
        let flags = PhysicsDebugFlags::all();
        assert!(flags.contains(PhysicsDebugFlags::COLLIDER_SHAPES));
        assert!(flags.contains(PhysicsDebugFlags::CHARACTER_SHAPE));
        assert!(flags.contains(PhysicsDebugFlags::VELOCITY_VECTORS));
    }

    #[test]
    fn flags_from_bits_truncate() {
        let flags = PhysicsDebugFlags::from_bits_truncate(0b11);
        assert!(flags.contains(PhysicsDebugFlags::COLLIDER_SHAPES));
        assert!(flags.contains(PhysicsDebugFlags::COLLIDER_AABBS));
        assert!(!flags.contains(PhysicsDebugFlags::CONTACT_POINTS));
    }

    #[test]
    fn buffer_push_and_drain() {
        let mut buffer = DebugDrawBuffer::new();
        buffer.commands.reserve(4);
        let capacity = buffer.commands.capacity();
        assert!(buffer.is_empty());
        assert_eq!(buffer.len(), 0);

        buffer.push(DebugDrawCommand::Line {
            start: Vec3::ZERO,
            end: Vec3::ONE,
            color: [1.0, 0.0, 0.0, 1.0],
        });
        buffer.push(DebugDrawCommand::WireSphere {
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
        let mut buffer = DebugDrawBuffer::new();
        let commands = buffer.drain();
        assert!(commands.is_empty());
    }

    #[test]
    fn config_defaults() {
        let config = PhysicsDebugConfig::default();
        assert!(!config.enabled);
        assert_eq!(config.flags, PhysicsDebugFlags::COLLIDER_SHAPES);
    }
}
