use acacia_core::Entity;
use glam::Vec3;
use smallvec::SmallVec;

use crate::conversions::vec3_from_rapier;
use crate::events::{
    CollisionEvent3D, CollisionEventKind3D, ContactPoint3D, JointBrokenEvent3D, TriggerEvent3D,
    TriggerEventKind3D,
};

use super::{entity_from_u64, entity_to_u64, PhysicsWorld3D};

impl PhysicsWorld3D {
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

            for manifold in &pair.manifolds {
                let normal = vec3_from_rapier(manifold.data.normal);
                let (t1, t2) = normal.any_orthonormal_pair();
                for sc in &manifold.data.solver_contacts {
                    let position = Vec3::new(sc.point.x, sc.point.y, sc.point.z);
                    contact_points.push(ContactPoint3D {
                        position,
                        normal,
                        penetration: -sc.dist,
                        impulse: sc.warmstart_impulse,
                    });
                    total_normal_impulse += sc.warmstart_impulse;
                    total_tangent_impulse +=
                        t1 * sc.warmstart_tangent_impulse[0] + t2 * sc.warmstart_tangent_impulse[1];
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
        drained.extend(self.pending_collision_events.drain(..));
        drained
    }

    /// Return pending collision events without draining them.
    pub fn collision_events(&self) -> &[CollisionEvent3D] {
        &self.pending_collision_events
    }

    /// Drain and return all pending trigger events since the last call.
    pub fn drain_trigger_events(&mut self) -> Vec<TriggerEvent3D> {
        let mut drained = Vec::with_capacity(self.pending_trigger_events.len());
        drained.extend(self.pending_trigger_events.drain(..));
        drained
    }

    /// Return pending trigger events without draining them.
    pub fn trigger_events(&self) -> &[TriggerEvent3D] {
        &self.pending_trigger_events
    }

    /// Drain and return all pending joint broken events since the last call.
    pub fn drain_joint_broken_events(&mut self) -> Vec<JointBrokenEvent3D> {
        let mut drained = Vec::with_capacity(self.pending_joint_broken_events.len());
        drained.extend(self.pending_joint_broken_events.drain(..));
        drained
    }
}
