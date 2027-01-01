use acacia_app::App;
use acacia_ecs::{FixedTimestep, WorldTransform3D};

use super::*;
use crate::{WaterPlugin, WaterSurface};

const STEP: f32 = 1.0 / 60.0;

fn clock() -> FixedTimestep {
    FixedTimestep {
        fixed_delta_secs: STEP,
        delta_secs: STEP,
        max_iterations: 1,
        ..FixedTimestep::new()
    }
}

fn still_water(app: &mut App) {
    let water = app.world.spawn();
    app.world.insert(
        water,
        WaterSurface {
            wind_speed: 0.0,
            ..WaterSurface::default()
        },
    );
    app.world.insert(water, WorldTransform3D::identity());
}

fn run(app: &mut App, steps: usize) {
    for _ in 0..steps {
        app.update();
    }
}

#[test]
fn a_world_without_physics_floats_nothing() {
    let mut app = App::new();
    app.add_plugin(WaterPlugin);
    app.add_resource(clock());
    still_water(&mut app);
    let body = app.world.spawn();
    app.world.insert(body, Buoyancy::default());
    app.world.insert(body, WorldTransform3D::identity());

    run(&mut app, 2);

    assert_eq!(app.world.resource::<Water>().len(), 1);
}

#[test]
fn float_bodies_converts_column_impulses_to_forces_divided_by_dt() {
    use acacia_core::{Entity, Quaternion, Vector3};
    use acacia_physics3d::backend::PhysicsBackend3D;
    use acacia_physics3d::events::{CollisionEvent3D, TriggerEvent3D};
    use acacia_physics3d::queries::{PhysicsHit3D, PhysicsOverlap3D, PhysicsQueryFilter3D};
    use acacia_physics3d::{
        Collider3D, ColliderShape3D, ForceBuffer3D, ForceEntry3D, Joint3D, PhysicsLiveEntities, PhysicsSettings3D,
        PhysicsWorld3D, Rigidbody3D,
    };
    use std::any::Any;

    struct StubBackend {
        body: Entity,
    }
    impl PhysicsBackend3D for StubBackend {
        fn sync_entity(
            &mut self,
            _: Entity,
            _: &Rigidbody3D,
            _: &WorldTransform3D,
            _: Option<&Collider3D>,
            _: &PhysicsSettings3D,
        ) {
        }
        fn rebuild_collider(&mut self, _: Entity, _: &Collider3D, _: bool) -> bool {
            false
        }
        fn sync_child_collider(&mut self, _: Entity, _: Entity, _: &Collider3D, _: Option<Vector3>) {}
        fn remove_body(&mut self, _: Entity) {}
        fn remove_collider(&mut self, _: Entity) {}
        fn cleanup_dead(&mut self, _: &PhysicsLiveEntities) {}
        fn has_body(&self, entity: Entity) -> bool {
            entity == self.body
        }
        fn has_collider(&self, _: Entity) -> bool {
            false
        }
        fn has_joint(&self, _: Entity) -> bool {
            false
        }
        fn body_count(&self) -> usize {
            1
        }
        fn collider_count(&self) -> usize {
            0
        }
        fn joint_count(&self) -> usize {
            0
        }
        fn tracked_entities(&self) -> Vec<Entity> {
            vec![self.body]
        }
        fn linear_velocity(&self, entity: Entity) -> Option<Vector3> {
            (entity == self.body).then_some(Vector3::ZERO)
        }
        fn angular_velocity(&self, entity: Entity) -> Option<Vector3> {
            (entity == self.body).then_some(Vector3::ZERO)
        }
        fn set_linear_velocity(&mut self, _: Entity, _: Vector3) {}
        fn set_angular_velocity(&mut self, _: Entity, _: Vector3) {}
        fn mass(&self, entity: Entity) -> Option<f32> {
            (entity == self.body).then_some(10.0)
        }
        fn is_sleeping(&self, entity: Entity) -> Option<bool> {
            (entity == self.body).then_some(false)
        }
        fn wake_up(&mut self, _: Entity) {}
        fn sleep(&mut self, _: Entity) {}
        fn center_of_mass(&self, entity: Entity) -> Option<Vector3> {
            (entity == self.body).then_some(Vector3::new(0.0, -1.0, 0.0))
        }
        fn move_position(&mut self, _: Entity, _: Vector3) {}
        fn move_rotation(&mut self, _: Entity, _: Quaternion) {}
        fn body_pose(&self, entity: Entity) -> Option<(Vector3, Quaternion)> {
            (entity == self.body).then_some((Vector3::new(0.0, -1.0, 0.0), Quaternion::IDENTITY))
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
        fn raycast(&self, _: Vector3, _: Vector3, _: f32, _: PhysicsQueryFilter3D) -> Option<PhysicsHit3D> {
            None
        }
        fn raycast_all(&self, _: Vector3, _: Vector3, _: f32, _: PhysicsQueryFilter3D) -> Vec<PhysicsHit3D> {
            Vec::new()
        }
        fn shape_cast(
            &self,
            _: &ColliderShape3D,
            _: Vector3,
            _: Quaternion,
            _: Vector3,
            _: f32,
            _: PhysicsQueryFilter3D,
        ) -> Option<PhysicsHit3D> {
            None
        }
        fn depenetration(
            &self,
            _: &ColliderShape3D,
            _: Vector3,
            _: Quaternion,
            _: f32,
            _: PhysicsQueryFilter3D,
        ) -> Vector3 {
            Vector3::ZERO
        }
        fn overlap_sphere(&self, _: Vector3, _: f32, _: PhysicsQueryFilter3D) -> Vec<PhysicsOverlap3D> {
            Vec::new()
        }
        fn overlap_box(&self, _: Vector3, _: Vector3, _: Quaternion, _: PhysicsQueryFilter3D) -> Vec<PhysicsOverlap3D> {
            Vec::new()
        }
        fn overlap_capsule(
            &self,
            _: Vector3,
            _: f32,
            _: f32,
            _: Quaternion,
            _: PhysicsQueryFilter3D,
        ) -> Vec<PhysicsOverlap3D> {
            Vec::new()
        }
        fn point_inside(&self, _: Vector3, _: PhysicsQueryFilter3D) -> Vec<PhysicsOverlap3D> {
            Vec::new()
        }
        fn as_any(&self) -> &dyn Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
    }

    let mut app = App::new();
    app.add_plugin(WaterPlugin);
    app.add_resource(clock());
    still_water(&mut app);
    let body = app.world.spawn();
    let buoyancy = Buoyancy::default();
    app.world.insert(body, buoyancy.clone());
    app.world.insert(body, WorldTransform3D::identity());
    app.add_resource(PhysicsWorld3D::from_backend(Box::new(StubBackend { body })));
    let config = PhysicsSettings3D::default();
    let gravity = config.gravity;
    app.add_resource(config);
    app.add_resource(ForceBuffer3D::new());

    app.update();

    let water = app.world.resource::<Water>();
    let snapshot = FloatingBody {
        position: Vector3::new(0.0, -1.0, 0.0).to_glam(),
        rotation: Quaternion::IDENTITY.to_glam(),
        center_of_mass: Vector3::new(0.0, -1.0, 0.0).to_glam(),
        velocity: Vector3::ZERO.to_glam(),
        angular_velocity: Vector3::ZERO.to_glam(),
        mass: 10.0,
    };
    let expected_force_y: f32 = buoyancy
        .compute_pushes(&snapshot, &water, gravity.to_glam(), STEP)
        .into_iter()
        .map(|push| push.impulse.y / STEP)
        .sum();
    drop(water);
    let entries = app.world.resource_mut::<ForceBuffer3D>().drain();
    let actual_force_y: f32 = entries
        .iter()
        .filter_map(|entry| match entry {
            ForceEntry3D::ForceAtPoint { entity, force, .. } if *entity == body => Some(force.y),
            _ => None,
        })
        .sum();
    assert!(
        (actual_force_y - expected_force_y).abs() < 1e-2,
        "{actual_force_y} vs {expected_force_y}"
    );
    assert!(actual_force_y > 10.0, "force must reflect / dt, got {actual_force_y}");
}
