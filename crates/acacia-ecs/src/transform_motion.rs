use acacia_core::__private::collections::HashMap;
use acacia_core::Entity;
use glam::Mat4;

use crate::World;

/// Why a transform teleport could not apply. A refused operation changes no
/// local pose, computed global pose or motion-reset request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransformTeleportError {
    EntityDead,
    RenderSnapshotInUse,
}

impl TransformTeleportError {
    pub const fn message(self) -> &'static str {
        match self {
            Self::EntityDead => "entity is not alive",
            Self::RenderSnapshotInUse => "render motion snapshot is in use; retry before the next render preparation",
        }
    }
}

impl core::fmt::Display for TransformTeleportError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(self.message())
    }
}

/// One frame's shared teleport destinations, sealed by its first history
/// consumer. All later consumers observe that same immutable snapshot.
#[derive(Default)]
pub struct TransformMotionResets {
    pending: HashMap<Entity, Mat4>,
    frame: HashMap<Entity, Mat4>,
    sealed: bool,
}

impl crate::Resource for TransformMotionResets {}

impl TransformMotionResets {
    pub fn get(&self, entity: Entity) -> Option<Mat4> {
        self.frame.get(&entity).copied()
    }

    pub fn iter(&self) -> impl Iterator<Item = (Entity, Mat4)> + '_ {
        self.frame.iter().map(|(entity, pose)| (*entity, *pose))
    }

    /// Publish once, immediately before the first applicable history consumer.
    /// Repeated preparation, cameras and outputs keep the same snapshot.
    pub fn seal(&mut self) {
        if !self.sealed {
            core::mem::swap(&mut self.pending, &mut self.frame);
            self.pending.clear();
            self.sealed = true;
        }
    }

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub(crate) fn extend(&mut self, destinations: impl Iterator<Item = (Entity, Mat4)>) {
        self.pending.extend(destinations);
    }
}

impl World {
    /// Validate before either an immediate pose write or a deferred enqueue.
    /// The operation checks this again when a deferred command applies.
    pub fn validate_transform_motion_write(&self, entity: Entity) -> Result<(), TransformTeleportError> {
        if !self.is_alive(entity) {
            return Err(TransformTeleportError::EntityDead);
        }
        if self
            .get_resource::<TransformMotionResets>()
            .is_some_and(|resets| resets.sealed)
        {
            return Err(TransformTeleportError::RenderSnapshotInUse);
        }
        Ok(())
    }

    /// Seal at first use, rather than at an earlier scheduling phase.
    pub fn begin_transform_motion_frame(&mut self) {
        if self.get_resource::<TransformMotionResets>().is_none() {
            self.insert_resource(TransformMotionResets::default());
        }
        self.resource_mut::<TransformMotionResets>().seal();
    }

    /// Retire a consumed snapshot and reopen writes. An update-only or otherwise
    /// unconsumed frame retains pending requests for its next history consumer.
    pub fn end_transform_motion_frame(&mut self) {
        if let Some(mut resets) = self.get_resource_mut::<TransformMotionResets>()
            && resets.sealed
        {
            resets.frame.clear();
            resets.sealed = false;
        }
    }
}

#[cfg(test)]
#[path = "tests/transform_motion.rs"]
mod tests;
