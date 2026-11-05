use acacia_core::Entity;
use glam::Vec3;
use rapier3d::geometry::NEW_CONTACT_BIT;
use rapier3d::parry::utils::PoseOpt;
use smallvec::SmallVec;

use crate::conversions::vec3_from_rapier;
use acacia_physics3d::{
    CollisionEvent3D, CollisionEventKind3D, ContactPoint3D, TriggerEvent3D, TriggerEventKind3D,
};

use super::{entity_from_u64, entity_to_u64, RapierBackend3D};

impl RapierBackend3D {
    /// Produce a canonical key for an entity pair (smaller raw value first).
    fn pair_key(a: Entity, b: Entity) -> [u64; 2] {
        let ra = entity_to_u64(a);
        let rb = entity_to_u64(b);
        if ra <= rb {
            [ra, rb]
        } else {
            [rb, ra]
        }
    }

    /// Read the NarrowPhase and populate `pending_collision_events` and `pending_trigger_events`.
    ///
    /// Emits `Enter` on the first step a pair is in contact, `Stay` on every subsequent step
    /// while contact persists, and `Exit` on the first step after contact ceases.
    pub(super) fn collect_events(&mut self) {
        self.event_collision_pairs_scratch.clear();
        self.event_trigger_pairs_scratch.clear();

        for pair in self.narrow_phase.contact_pairs() {
            let entity_a = match self.collider_to_entity.get(&pair.collider1) {
                Some(&e) => e,
                None => continue,
            };
            let entity_b = match self.collider_to_entity.get(&pair.collider2) {
                Some(&e) => e,
                None => continue,
            };

            if !pair.has_any_active_contact() {
                continue;
            }
            let (Some(collider_a), Some(collider_b)) = (
                self.collider_set.get(pair.collider1),
                self.collider_set.get(pair.collider2),
            ) else {
                continue;
            };

            let key = Self::pair_key(entity_a, entity_b);
            self.event_collision_pairs_scratch.insert(key);

            let kind = if self.active_collisions.contains(&key) {
                CollisionEventKind3D::Stay
            } else {
                CollisionEventKind3D::Enter
            };

            let mut contact_points: SmallVec<[ContactPoint3D; 4]> = SmallVec::new();
            let mut total_normal_impulse = 0.0_f32;
            let mut total_tangent_impulse = Vec3::ZERO;

            for manifold in pair.solver_manifolds() {
                let normal = vec3_from_rapier(manifold.data.normal);
                let pose_a = manifold.subshape_pos1().prepend_to(collider_a.position());
                let pose_b = manifold.subshape_pos2().prepend_to(collider_b.position());
                for sc in &manifold.data.solver_contacts {
                    // Solver contacts hold body-local anchors and no impulses;
                    // both live on the manifold point they were made from.
                    let id = sc.contact_id[0] & !NEW_CONTACT_BIT;
                    let Some(point) = manifold.points.get(id as usize) else {
                        continue;
                    };
                    let position = (pose_a * point.local_p1).midpoint(pose_b * point.local_p2);
                    contact_points.push(ContactPoint3D {
                        position: vec3_from_rapier(position),
                        normal,
                        penetration: -sc.dist,
                        impulse: point.data.warmstart_impulse,
                    });
                    total_normal_impulse += point.data.warmstart_impulse;
                    total_tangent_impulse += vec3_from_rapier(point.data.warmstart_tangent_world);
                }
            }

            self.pending_collision_events.push(CollisionEvent3D {
                entity_a,
                entity_b,
                kind,
                contact_points,
                total_normal_impulse,
                total_tangent_impulse,
            });
        }

        for &key in &self.active_collisions {
            if !self.event_collision_pairs_scratch.contains(&key) {
                let ea = entity_from_u64(key[0]);
                let eb = entity_from_u64(key[1]);
                self.pending_collision_events.push(CollisionEvent3D {
                    entity_a: ea,
                    entity_b: eb,
                    kind: CollisionEventKind3D::Exit,
                    contact_points: SmallVec::new(),
                    total_normal_impulse: 0.0,
                    total_tangent_impulse: Vec3::ZERO,
                });
            }
        }

        for (h1, h2, intersecting) in self.narrow_phase.intersection_pairs() {
            if !intersecting {
                continue;
            }

            let entity_a = match self.collider_to_entity.get(&h1) {
                Some(&e) => e,
                None => continue,
            };
            let entity_b = match self.collider_to_entity.get(&h2) {
                Some(&e) => e,
                None => continue,
            };

            let key = Self::pair_key(entity_a, entity_b);
            self.event_trigger_pairs_scratch.insert(key);

            let kind = if self.active_triggers.contains(&key) {
                TriggerEventKind3D::Stay
            } else {
                TriggerEventKind3D::Enter
            };
            self.pending_trigger_events.push(TriggerEvent3D {
                entity_a,
                entity_b,
                kind,
            });
        }

        for &key in &self.active_triggers {
            if !self.event_trigger_pairs_scratch.contains(&key) {
                let ea = entity_from_u64(key[0]);
                let eb = entity_from_u64(key[1]);
                self.pending_trigger_events.push(TriggerEvent3D {
                    entity_a: ea,
                    entity_b: eb,
                    kind: TriggerEventKind3D::Exit,
                });
            }
        }

        self.active_collisions.clear();
        self.active_collisions
            .extend(self.event_collision_pairs_scratch.iter().copied());
        self.active_triggers.clear();
        self.active_triggers
            .extend(self.event_trigger_pairs_scratch.iter().copied());
        self.event_collision_pairs_scratch.clear();
        self.event_trigger_pairs_scratch.clear();
    }

    /// Drain and return all pending collision events (Enter, Stay, Exit) since the last call.
    pub fn drain_collision_events(&mut self) -> Vec<CollisionEvent3D> {
        let mut drained = Vec::with_capacity(self.pending_collision_events.len());
        drained.append(&mut self.pending_collision_events);
        drained
    }

    /// Return pending collision events without draining them.
    pub fn collision_events(&self) -> &[CollisionEvent3D] {
        &self.pending_collision_events
    }

    /// Drain and return all pending trigger events since the last call.
    pub fn drain_trigger_events(&mut self) -> Vec<TriggerEvent3D> {
        let mut drained = Vec::with_capacity(self.pending_trigger_events.len());
        drained.append(&mut self.pending_trigger_events);
        drained
    }

    /// Return pending trigger events without draining them.
    pub fn trigger_events(&self) -> &[TriggerEvent3D] {
        &self.pending_trigger_events
    }
}
