use acacia_physics3d::{CollisionEvent3D, TriggerEvent3D};

use super::RapierBackend3D;

impl RapierBackend3D {
    pub(super) fn collect_events(&mut self) {
        self.core.collect_events(
            false,
            &mut self.pending_collision_events,
            &mut self.pending_trigger_events,
            |entity_a, entity_b, kind, contact_points, total_normal_impulse, total_tangent_impulse| CollisionEvent3D {
                entity_a,
                entity_b,
                kind,
                contact_points,
                total_normal_impulse,
                total_tangent_impulse,
            },
            |entity_a, entity_b, kind| TriggerEvent3D {
                entity_a,
                entity_b,
                kind,
            },
        );
    }

    pub fn drain_collision_events(&mut self) -> Vec<CollisionEvent3D> {
        let mut drained = Vec::with_capacity(self.pending_collision_events.len());
        drained.append(&mut self.pending_collision_events);
        drained
    }

    pub fn collision_events(&self) -> &[CollisionEvent3D] {
        &self.pending_collision_events
    }

    pub fn drain_trigger_events(&mut self) -> Vec<TriggerEvent3D> {
        let mut drained = Vec::with_capacity(self.pending_trigger_events.len());
        drained.append(&mut self.pending_trigger_events);
        drained
    }

    pub fn trigger_events(&self) -> &[TriggerEvent3D] {
        &self.pending_trigger_events
    }
}
