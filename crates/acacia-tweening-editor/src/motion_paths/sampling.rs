//! A tween's motion paths in a world: each position target's world
//! positions along the clip, from the clip's own evaluation, and the frame
//! that carries a key's local value to the world.

use acacia_core::Entity;
use acacia_core::engine::ToGlam;
use acacia_ecs::{Parent, World, WorldTransform2D, WorldTransform3D};
use acacia_tween::{TweenBindings, TweenClip, TweenError, TweenPreview};
use glam::{Quat, Vec3};

/// Samples of a path per second of the clip's duration.
pub const SAMPLES_PER_SECOND: f64 = 64.0;
/// The fewest samples of any path.
pub const MIN_SAMPLES: usize = 32;

/// The number of samples of a path of a clip lasting `duration` seconds.
pub fn sample_count(duration: f64) -> usize {
    ((duration * SAMPLES_PER_SECOND).ceil() as usize).max(MIN_SAMPLES)
}

/// A position target's node: whether the target holds a 2D or 3D value, and
/// whether the value is local to the node's parent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PositionProbe {
    pub entity: Entity,
    pub dimension: Dimension,
    pub local: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dimension {
    D2,
    D3,
}

impl Dimension {
    pub const fn components(self) -> usize {
        match self {
            Self::D2 => 2,
            Self::D3 => 3,
        }
    }
}

/// The world positions of each of `probes`, sampled along `clip` at
/// `sample_count(duration)` evenly spaced times from 0 to `duration`
/// inclusive. The clip's values are put back before this returns.
pub fn sample_paths(
    world: &mut World,
    clip: &TweenClip,
    bindings: &TweenBindings,
    probes: &[PositionProbe],
    duration: f64,
) -> Result<Vec<Vec<Vec3>>, TweenError> {
    let count = sample_count(duration);
    let mut paths = vec![Vec::with_capacity(count); probes.len()];
    let mut preview = TweenPreview::begin(world, clip, bindings)?;
    let sampled = (0..count).try_for_each(|index| {
        preview.seek(duration * index as f64 / (count - 1) as f64)?;
        let world = preview.world_mut();
        world.propagate_transforms_3d();
        world.propagate_transforms_2d();
        for (path, probe) in paths.iter_mut().zip(probes) {
            path.push(world_position(world, *probe).unwrap_or(Vec3::ZERO));
        }
        Ok(())
    });
    let restored = preview.restore();
    drop(preview);
    world.propagate_transforms_3d();
    world.propagate_transforms_2d();
    sampled.and(restored).map(|()| paths)
}

/// The world position of `probe`'s node, when it carries a global transform.
pub fn world_position(world: &World, probe: PositionProbe) -> Option<Vec3> {
    match probe.dimension {
        Dimension::D3 => world
            .get_component::<WorldTransform3D>(probe.entity)
            .map(|global| global.position())
            .to_glam(),
        Dimension::D2 => world
            .get_component::<WorldTransform2D>(probe.entity)
            .map(|global| global.position().to_glam().extend(0.0)),
    }
}

/// A coordinate frame: what turns the local values of a target into world
/// positions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Frame {
    pub const IDENTITY: Self = Self {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    /// The frame `probe`'s value is in: the node's parent for a local
    /// target, the world otherwise.
    pub fn of(world: &World, probe: PositionProbe) -> Self {
        if !probe.local {
            return Self::IDENTITY;
        }
        let Some(parent) = world.get_component::<Parent>(probe.entity).map(|parent| parent.0) else {
            return Self::IDENTITY;
        };
        match probe.dimension {
            Dimension::D3 => world.get_component::<WorldTransform3D>(parent).map(|global| Self {
                translation: global.position().to_glam(),
                rotation: global.rotation().to_glam(),
                scale: global.scale().to_glam(),
            }),
            Dimension::D2 => world.get_component::<WorldTransform2D>(parent).map(|global| Self {
                translation: global.position().to_glam().extend(0.0),
                rotation: Quat::from_rotation_z(global.rotation()),
                scale: global.scale().to_glam().extend(1.0),
            }),
        }
        .unwrap_or(Self::IDENTITY)
    }

    pub fn to_world(&self, local: Vec3) -> Vec3 {
        self.translation + self.rotation * (self.scale * local)
    }

    /// The local value that is `world` in this frame; `None` for a frame
    /// that flattens an axis.
    pub fn to_local(&self, world: Vec3) -> Option<Vec3> {
        (self.scale.abs().min_element() > f32::EPSILON)
            .then(|| (self.rotation.inverse() * (world - self.translation)) / self.scale)
    }
}

#[cfg(test)]
#[path = "../tests/motion_paths/sampling.rs"]
mod tests;
