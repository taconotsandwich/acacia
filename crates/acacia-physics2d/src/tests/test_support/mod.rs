//! A 2D physics backend that keeps the bodies a test builds by hand and
//! records the bodies it is asked to sync and the scene queries it is asked,
//! answering each query with a canned value,
//! and the world registry that mints its worlds on it: what the engine
//! gravity tests and the script tests hand a world.

use acacia_core::engine::EntityBits;
use std::any::Any;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use acacia_core::{Entity, Vector2};
use acacia_physics_core::PhysicsLiveEntities;

use crate::backend::PhysicsBackend2D;
use crate::{
    Collider2D, ColliderShape2D, CollisionEvent2D, ForceEntry2D, Joint2D, PhysicsHit2D, PhysicsOverlap2D,
    PhysicsQueryFilter2D, PhysicsWorlds2D, Rigidbody2D, TriggerEvent2D,
};

/// A scene query the backend was asked, with its arguments.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Query {
    Raycast {
        origin: Vector2,
        direction: Vector2,
        max_distance: f32,
        filter: PhysicsQueryFilter2D,
    },
    RaycastAll {
        origin: Vector2,
        direction: Vector2,
        max_distance: f32,
        filter: PhysicsQueryFilter2D,
    },
    ShapeCast {
        shape: ColliderShape2D,
        origin: Vector2,
        angle: f32,
        direction: Vector2,
        max_distance: f32,
        filter: PhysicsQueryFilter2D,
    },
    Depenetration {
        shape: ColliderShape2D,
        origin: Vector2,
        angle: f32,
        skin_width: f32,
        filter: PhysicsQueryFilter2D,
    },
    OverlapCircle {
        center: Vector2,
        radius: f32,
        filter: PhysicsQueryFilter2D,
    },
    OverlapBox {
        center: Vector2,
        half_extents: Vector2,
        angle: f32,
        filter: PhysicsQueryFilter2D,
    },
    PointInside {
        point: Vector2,
        filter: PhysicsQueryFilter2D,
    },
}

/// The hit every ray and shape cast answers, and the first `raycast_all`
/// answers.
pub(crate) fn hit() -> PhysicsHit2D {
    PhysicsHit2D {
        entity: Entity::new(4, 1),
        point: Vector2::new(1.0, 2.0),
        normal: Vector2::UNIT_Y,
        distance: 2.5,
    }
}

/// The second hit `raycast_all` answers.
pub(crate) fn far_hit() -> PhysicsHit2D {
    PhysicsHit2D {
        entity: Entity::new(5, 2),
        point: Vector2::new(1.0, 9.0),
        normal: -Vector2::UNIT_Y,
        distance: 8.5,
    }
}

/// The overlap every overlap query answers.
pub(crate) fn overlap() -> PhysicsOverlap2D {
    PhysicsOverlap2D {
        entity: Entity::new(6, 3),
    }
}

/// The push every depenetration answers.
pub(crate) const PUSH: Vector2 = Vector2::new(0.25, -0.5);

/// The queries the [`TestBackend`]s of a registry were asked, shared
/// with the test that built the registry.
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

/// A world registry whose worlds start with `default_gravity` and run on
/// [`TestBackend`]s that record into `queries`.
pub(crate) fn recording_worlds(queries: &Queries, default_gravity: Vector2) -> PhysicsWorlds2D {
    let queries = queries.clone();
    PhysicsWorlds2D::from_backend_factory(Arc::new(move |_gravity: Vector2| backend(&queries)), default_gravity)
}

fn backend(queries: &Queries) -> Box<dyn PhysicsBackend2D> {
    Box::new(TestBackend::recording(queries))
}

/// What a built body holds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Body {
    pub(crate) linear_velocity: Vector2,
    pub(crate) angular_velocity: f32,
    pub(crate) asleep: bool,
}

/// A backend that keeps the bodies a test builds by hand and records the
/// scene queries it is asked.
#[derive(Default)]
pub(crate) struct TestBackend {
    /// The bodies the test built, by entity.
    pub(crate) bodies: HashMap<Entity, Body>,
    /// The entities whose body the systems asked it to sync, oldest first.
    pub(crate) synced: Vec<Entity>,
    queries: Queries,
    collisions: Vec<CollisionEvent2D>,
    triggers: Vec<TriggerEvent2D>,
}

impl TestBackend {
    /// A backend with no bodies that records into `queries`.
    fn recording(queries: &Queries) -> Self {
        Self {
            queries: queries.clone(),
            ..Self::default()
        }
    }
}

impl PhysicsBackend2D for TestBackend {
    fn sync_entity(&mut self, entity: Entity, _: &Rigidbody2D, _: Vector2, _: f32, _: Option<&Collider2D>) {
        self.synced.push(entity);
    }
    fn rebuild_collider(&mut self, _: Entity, _: &Collider2D) {}
    fn sync_child_collider(&mut self, _: Entity, _: Entity, _: &Collider2D, _: Vector2, _: f32) {}
    fn remove_body(&mut self, entity: Entity) {
        self.bodies.remove(&entity);
    }
    fn cleanup_dead(&mut self, _: &PhysicsLiveEntities) {}
    fn has_body(&self, entity: Entity) -> bool {
        self.bodies.contains_key(&entity)
    }
    fn has_collider(&self, _: Entity) -> bool {
        false
    }
    fn has_joint(&self, _: Entity) -> bool {
        false
    }
    fn body_count(&self) -> usize {
        self.bodies.len()
    }
    fn collider_count(&self) -> usize {
        0
    }
    fn joint_count(&self) -> usize {
        0
    }
    fn linear_velocity(&self, entity: Entity) -> Option<Vector2> {
        self.bodies.get(&entity).map(|body| body.linear_velocity)
    }
    fn angular_velocity(&self, entity: Entity) -> Option<f32> {
        self.bodies.get(&entity).map(|body| body.angular_velocity)
    }
    fn set_linear_velocity(&mut self, entity: Entity, velocity: Vector2) {
        if let Some(body) = self.bodies.get_mut(&entity) {
            body.linear_velocity = velocity;
        }
    }
    fn set_angular_velocity(&mut self, entity: Entity, velocity: f32) {
        if let Some(body) = self.bodies.get_mut(&entity) {
            body.angular_velocity = velocity;
        }
    }
    fn wake_up(&mut self, entity: Entity) {
        if let Some(body) = self.bodies.get_mut(&entity) {
            body.asleep = false;
        }
    }
    fn move_position(&mut self, _: Entity, _: Vector2) {}
    fn move_rotation(&mut self, _: Entity, _: f32) {}
    fn tracked_entities(&self) -> Vec<Entity> {
        self.bodies.keys().copied().collect()
    }
    fn apply_force_entry(&mut self, _: &ForceEntry2D) {}
    fn step(&mut self, _: f32, _: Vector2) {}
    fn sync_joint(&mut self, _: Entity, _: Entity, _: Entity, _: &Joint2D) {}
    fn joint_break_magnitudes(&self, _: Entity, _: f32) -> Option<(f32, f32)> {
        None
    }
    fn remove_joint(&mut self, _: Entity) {}
    fn body_pose(&self, _: Entity) -> Option<(Vector2, f32)> {
        None
    }
    fn drain_collision_events(&mut self) -> Vec<CollisionEvent2D> {
        Vec::new()
    }
    fn drain_collision_events_iter(&mut self) -> std::vec::Drain<'_, CollisionEvent2D> {
        self.collisions.drain(..)
    }
    fn collision_events(&self) -> &[CollisionEvent2D] {
        &[]
    }
    fn drain_trigger_events(&mut self) -> Vec<TriggerEvent2D> {
        Vec::new()
    }
    fn drain_trigger_events_iter(&mut self) -> std::vec::Drain<'_, TriggerEvent2D> {
        self.triggers.drain(..)
    }
    fn trigger_events(&self) -> &[TriggerEvent2D] {
        &[]
    }
    fn raycast(
        &self,
        origin: Vector2,
        direction: Vector2,
        max_distance: f32,
        query: PhysicsQueryFilter2D,
    ) -> Option<PhysicsHit2D> {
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
        origin: Vector2,
        direction: Vector2,
        max_distance: f32,
        query: PhysicsQueryFilter2D,
    ) -> Vec<PhysicsHit2D> {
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
        shape: &ColliderShape2D,
        origin: Vector2,
        angle: f32,
        direction: Vector2,
        max_distance: f32,
        query: PhysicsQueryFilter2D,
    ) -> Option<PhysicsHit2D> {
        self.queries.record(Query::ShapeCast {
            shape: shape.clone(),
            origin,
            angle,
            direction,
            max_distance,
            filter: query,
        });
        Some(hit())
    }

    fn depenetration(
        &self,
        shape: &ColliderShape2D,
        origin: Vector2,
        angle: f32,
        skin_width: f32,
        query: PhysicsQueryFilter2D,
    ) -> Vector2 {
        self.queries.record(Query::Depenetration {
            shape: shape.clone(),
            origin,
            angle,
            skin_width,
            filter: query,
        });
        PUSH
    }

    fn overlap_circle(&self, center: Vector2, radius: f32, query: PhysicsQueryFilter2D) -> Vec<PhysicsOverlap2D> {
        self.queries.record(Query::OverlapCircle {
            center,
            radius,
            filter: query,
        });
        vec![overlap()]
    }

    fn overlap_box(
        &self,
        center: Vector2,
        half_extents: Vector2,
        angle: f32,
        query: PhysicsQueryFilter2D,
    ) -> Vec<PhysicsOverlap2D> {
        self.queries.record(Query::OverlapBox {
            center,
            half_extents,
            angle,
            filter: query,
        });
        vec![overlap()]
    }

    fn point_inside(&self, point: Vector2, query: PhysicsQueryFilter2D) -> Vec<PhysicsOverlap2D> {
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
