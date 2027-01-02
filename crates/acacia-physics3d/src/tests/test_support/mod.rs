//! A 3D physics backend that keeps the bodies and colliders a test builds by
//! hand and records the scene queries it is asked, answering each with a
//! canned value, so a test sees what a script function forwarded and that it
//! returns the world's answer. It also records the collider each body sync
//! hands it.

use acacia_core::engine::EntityBits;
use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use acacia_core::{Entity, Quaternion, Vector3};
use acacia_ecs::WorldTransform3D;

use crate::backend::PhysicsBackend3D;
use crate::{
    Collider3D, ColliderShape3D, CollisionEvent3D, ForceEntry3D, Joint3D, PhysicsHit3D, PhysicsLiveEntities,
    PhysicsOverlap3D, PhysicsQueryFilter3D, PhysicsSettings3D, Rigidbody3D, TriggerEvent3D,
};

/// A scene query the backend was asked, with its arguments.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Query {
    Raycast {
        origin: Vector3,
        direction: Vector3,
        max_distance: f32,
        filter: PhysicsQueryFilter3D,
    },
    RaycastAll {
        origin: Vector3,
        direction: Vector3,
        max_distance: f32,
        filter: PhysicsQueryFilter3D,
    },
    ShapeCast {
        shape: ColliderShape3D,
        origin: Vector3,
        rotation: Quaternion,
        direction: Vector3,
        max_distance: f32,
        filter: PhysicsQueryFilter3D,
    },
    Depenetration {
        shape: ColliderShape3D,
        origin: Vector3,
        rotation: Quaternion,
        skin_width: f32,
        filter: PhysicsQueryFilter3D,
    },
    OverlapSphere {
        center: Vector3,
        radius: f32,
        filter: PhysicsQueryFilter3D,
    },
    OverlapBox {
        center: Vector3,
        half_extents: Vector3,
        rotation: Quaternion,
        filter: PhysicsQueryFilter3D,
    },
    OverlapCapsule {
        center: Vector3,
        half_height: f32,
        radius: f32,
        rotation: Quaternion,
        filter: PhysicsQueryFilter3D,
    },
    PointInside {
        point: Vector3,
        filter: PhysicsQueryFilter3D,
    },
}

/// The hit every ray and shape cast answers, and the first `raycast_all`
/// answers.
pub(crate) fn hit() -> PhysicsHit3D {
    PhysicsHit3D {
        entity: Entity::new(4, 1),
        point: Vector3::new(1.0, 2.0, 3.0),
        normal: Vector3::UNIT_Y,
        distance: 2.5,
    }
}

/// The second hit `raycast_all` answers.
pub(crate) fn far_hit() -> PhysicsHit3D {
    PhysicsHit3D {
        entity: Entity::new(5, 2),
        point: Vector3::new(1.0, 2.0, 9.0),
        normal: -Vector3::UNIT_Z,
        distance: 8.5,
    }
}

/// The overlap every overlap query answers.
pub(crate) fn overlap() -> PhysicsOverlap3D {
    PhysicsOverlap3D {
        entity: Entity::new(6, 3),
    }
}

/// The push every depenetration answers.
pub(crate) const PUSH: Vector3 = Vector3::new(0.25, -0.5, 1.0);

/// The queries a [`TestBackend`] was asked, shared with the test that
/// handed the backend to a world.
#[derive(Clone, Default)]
pub(crate) struct Queries(Arc<Mutex<Vec<Query>>>);

impl Queries {
    /// The queries asked since the last call, oldest first.
    pub(crate) fn take(&self) -> Vec<Query> {
        std::mem::take(&mut *self.0.lock().expect("no query panics while it records"))
    }

    fn record(&self, query: Query) {
        self.0.lock().expect("no query panics while it records").push(query);
    }
}

/// The live bodies and joints one cleanup handed a [`TestBackend`], sorted.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Cleanup {
    pub(crate) bodies: Vec<Entity>,
    pub(crate) joints: Vec<Entity>,
}

/// The cleanups a [`TestBackend`] ran, shared with the test that handed the
/// backend to a world.
#[derive(Clone, Default)]
pub(crate) struct Cleanups(Arc<Mutex<Vec<Cleanup>>>);

impl Cleanups {
    /// The cleanups since the last call, oldest first.
    pub(crate) fn take(&self) -> Vec<Cleanup> {
        std::mem::take(&mut *self.0.lock().expect("no cleanup panics while it records"))
    }

    fn record(&self, live: &PhysicsLiveEntities) {
        let sorted = |entities: &hashbrown::HashSet<Entity>| {
            let mut entities: Vec<Entity> = entities.iter().copied().collect();
            entities.sort_unstable();
            entities
        };
        self.0
            .lock()
            .expect("no cleanup panics while it records")
            .push(Cleanup {
                bodies: sorted(&live.bodies),
                joints: sorted(&live.joints),
            });
    }
}

/// What a built body holds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Body {
    pub(crate) linear_velocity: Vector3,
    pub(crate) angular_velocity: Vector3,
    pub(crate) asleep: bool,
    pub(crate) target_position: Option<Vector3>,
    pub(crate) target_rotation: Option<Quaternion>,
    pub(crate) mass: f32,
    pub(crate) center_of_mass: Vector3,
}

/// A backend that keeps the bodies a test builds by hand and records the
/// scene queries it is asked.
#[derive(Default)]
pub(crate) struct TestBackend {
    /// The bodies the test built, by entity.
    pub(crate) bodies: HashMap<Entity, Body>,
    /// The entities whose collider the test built. A rebuild of one succeeds.
    pub(crate) colliders: HashSet<Entity>,
    /// The collider each body sync handed over, oldest first.
    pub(crate) synced_colliders: Vec<(Entity, Option<Collider3D>)>,
    queries: Queries,
    cleanups: Cleanups,
}

impl TestBackend {
    /// A backend with no bodies that records into `queries`.
    pub(crate) fn recording(queries: &Queries) -> Self {
        Self {
            queries: queries.clone(),
            ..Self::default()
        }
    }

    /// A backend with no bodies that records its cleanups into `cleanups`.
    pub(crate) fn recording_cleanups(cleanups: &Cleanups) -> Self {
        Self {
            cleanups: cleanups.clone(),
            ..Self::default()
        }
    }
}

impl PhysicsBackend3D for TestBackend {
    fn sync_entity(
        &mut self,
        entity: Entity,
        _: &Rigidbody3D,
        _: &WorldTransform3D,
        collider: Option<&Collider3D>,
        _: &PhysicsSettings3D,
    ) {
        self.synced_colliders.push((entity, collider.cloned()));
    }
    fn rebuild_collider(&mut self, entity: Entity, _: &Collider3D, _: bool) -> bool {
        self.colliders.contains(&entity)
    }
    fn sync_child_collider(&mut self, _: Entity, _: Entity, _: &Collider3D, _: Option<Vector3>) {}
    fn remove_body(&mut self, entity: Entity) {
        self.bodies.remove(&entity);
    }
    fn remove_collider(&mut self, _: Entity) {}
    fn cleanup_dead(&mut self, live: &PhysicsLiveEntities) {
        self.cleanups.record(live);
    }
    fn has_body(&self, entity: Entity) -> bool {
        self.bodies.contains_key(&entity)
    }
    fn has_collider(&self, entity: Entity) -> bool {
        self.colliders.contains(&entity)
    }
    fn has_joint(&self, _: Entity) -> bool {
        false
    }
    fn body_count(&self) -> usize {
        self.bodies.len()
    }
    fn collider_count(&self) -> usize {
        self.colliders.len()
    }
    fn joint_count(&self) -> usize {
        0
    }
    fn tracked_entities(&self) -> Vec<Entity> {
        self.bodies.keys().copied().collect()
    }
    fn linear_velocity(&self, entity: Entity) -> Option<Vector3> {
        self.bodies.get(&entity).map(|body| body.linear_velocity)
    }
    fn angular_velocity(&self, entity: Entity) -> Option<Vector3> {
        self.bodies.get(&entity).map(|body| body.angular_velocity)
    }
    fn set_linear_velocity(&mut self, entity: Entity, velocity: Vector3) {
        if let Some(body) = self.bodies.get_mut(&entity) {
            body.linear_velocity = velocity;
        }
    }
    fn set_angular_velocity(&mut self, entity: Entity, velocity: Vector3) {
        if let Some(body) = self.bodies.get_mut(&entity) {
            body.angular_velocity = velocity;
        }
    }
    fn mass(&self, entity: Entity) -> Option<f32> {
        self.bodies.get(&entity).map(|body| body.mass)
    }
    fn is_sleeping(&self, entity: Entity) -> Option<bool> {
        self.bodies.get(&entity).map(|body| body.asleep)
    }
    fn wake_up(&mut self, entity: Entity) {
        if let Some(body) = self.bodies.get_mut(&entity) {
            body.asleep = false;
        }
    }
    fn sleep(&mut self, entity: Entity) {
        if let Some(body) = self.bodies.get_mut(&entity) {
            *body = Body {
                linear_velocity: Vector3::ZERO,
                angular_velocity: Vector3::ZERO,
                asleep: true,
                ..*body
            };
        }
    }
    fn center_of_mass(&self, entity: Entity) -> Option<Vector3> {
        self.bodies.get(&entity).map(|body| body.center_of_mass)
    }
    fn move_position(&mut self, entity: Entity, target: Vector3) {
        if let Some(body) = self.bodies.get_mut(&entity) {
            body.target_position = Some(target);
        }
    }
    fn move_rotation(&mut self, entity: Entity, target: Quaternion) {
        if let Some(body) = self.bodies.get_mut(&entity) {
            body.target_rotation = Some(target);
        }
    }
    fn body_pose(&self, _: Entity) -> Option<(Vector3, Quaternion)> {
        None
    }
    fn apply_force_entry(&mut self, _: &ForceEntry3D) {}
    fn step(&mut self, _: &PhysicsSettings3D) {}
    fn sync_joint(&mut self, _: Entity, _: Entity, _: Entity, _: &Joint3D) {}
    fn joint_break_magnitudes(&self, _: Entity, _: f32) -> Option<(f32, f32)> {
        None
    }
    fn remove_joint(&mut self, _: Entity) {}
    fn drain_collision_events(&mut self) -> Vec<CollisionEvent3D> {
        Vec::new()
    }
    fn drain_trigger_events(&mut self) -> Vec<TriggerEvent3D> {
        Vec::new()
    }
    fn collision_events(&self) -> &[CollisionEvent3D] {
        &[]
    }
    fn trigger_events(&self) -> &[TriggerEvent3D] {
        &[]
    }
    fn raycast(
        &self,
        origin: Vector3,
        direction: Vector3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        self.queries.record(Query::Raycast {
            origin,
            direction,
            max_distance,
            filter: query,
        });
        Some(hit())
    }

    fn raycast_all(
        &self,
        origin: Vector3,
        direction: Vector3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Vec<PhysicsHit3D> {
        self.queries.record(Query::RaycastAll {
            origin,
            direction,
            max_distance,
            filter: query,
        });
        vec![hit(), far_hit()]
    }

    fn shape_cast(
        &self,
        shape: &ColliderShape3D,
        origin: Vector3,
        rotation: Quaternion,
        direction: Vector3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        self.queries.record(Query::ShapeCast {
            shape: shape.clone(),
            origin,
            rotation,
            direction,
            max_distance,
            filter: query,
        });
        Some(hit())
    }

    fn depenetration(
        &self,
        shape: &ColliderShape3D,
        origin: Vector3,
        rotation: Quaternion,
        skin_width: f32,
        query: PhysicsQueryFilter3D,
    ) -> Vector3 {
        self.queries.record(Query::Depenetration {
            shape: shape.clone(),
            origin,
            rotation,
            skin_width,
            filter: query,
        });
        PUSH
    }

    fn overlap_sphere(&self, center: Vector3, radius: f32, query: PhysicsQueryFilter3D) -> Vec<PhysicsOverlap3D> {
        self.queries.record(Query::OverlapSphere {
            center,
            radius,
            filter: query,
        });
        vec![overlap()]
    }

    fn overlap_box(
        &self,
        center: Vector3,
        half_extents: Vector3,
        rotation: Quaternion,
        query: PhysicsQueryFilter3D,
    ) -> Vec<PhysicsOverlap3D> {
        self.queries.record(Query::OverlapBox {
            center,
            half_extents,
            rotation,
            filter: query,
        });
        vec![overlap()]
    }

    fn overlap_capsule(
        &self,
        center: Vector3,
        half_height: f32,
        radius: f32,
        rotation: Quaternion,
        query: PhysicsQueryFilter3D,
    ) -> Vec<PhysicsOverlap3D> {
        self.queries.record(Query::OverlapCapsule {
            center,
            half_height,
            radius,
            rotation,
            filter: query,
        });
        vec![overlap()]
    }

    fn point_inside(&self, point: Vector3, query: PhysicsQueryFilter3D) -> Vec<PhysicsOverlap3D> {
        self.queries.record(Query::PointInside { point, filter: query });
        vec![overlap()]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
