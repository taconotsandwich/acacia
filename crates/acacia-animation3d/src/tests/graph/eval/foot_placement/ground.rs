use std::any::Any;

use acacia_core::Entity;
use acacia_ecs::GlobalTransform3D;
use acacia_physics3d::queries::PhysicsQueryFilter3D;
use acacia_physics3d::{
    Collider3D, ColliderProps3D, CollisionEvent3D, CollisionMatrix3D, ForceEntry3D, Joint3D,
    Layers3D, OverlapHit3D, PhysicsBackend3D, PhysicsConfig3D, PhysicsHit3D, QueryShape3D,
    Rigidbody3D, TriggerEvent3D,
};
use glam::{Quat, Vec3};

/// Level ground at height `left` where world x is below `split_x` and at
/// `right` elsewhere; `None` is a hole. Foot placement of an upright character
/// only casts rays straight down, so no other query is expected.
pub(super) struct StepGround {
    pub(super) split_x: f32,
    pub(super) left: Option<f32>,
    pub(super) right: Option<f32>,
}

impl PhysicsBackend3D for StepGround {
    fn raycast(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        _: u32,
    ) -> Option<PhysicsHit3D> {
        assert!(direction.abs_diff_eq(Vec3::NEG_Y, 1e-6), "{direction}");
        let height = if origin.x < self.split_x {
            self.left
        } else {
            self.right
        }?;
        let distance = (height - origin.y) / direction.y;
        (0.0..=max_distance)
            .contains(&distance)
            .then(|| PhysicsHit3D {
                entity: Entity::new(1, 1),
                point: origin + direction * distance,
                normal: Vec3::Y,
                distance,
            })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn sync_entity(
        &mut self,
        _: Entity,
        _: &Rigidbody3D,
        _: &GlobalTransform3D,
        _: Option<&Collider3D>,
        _: Option<&ColliderProps3D>,
        _: Option<&Layers3D>,
        _: &CollisionMatrix3D,
        _: &PhysicsConfig3D,
    ) {
        unreachable!()
    }

    fn rebuild_collider(
        &mut self,
        _: Entity,
        _: &Collider3D,
        _: Option<&ColliderProps3D>,
        _: Option<&Layers3D>,
        _: &CollisionMatrix3D,
        _: bool,
    ) -> bool {
        unreachable!()
    }

    fn sync_child_collider(
        &mut self,
        _: Entity,
        _: Entity,
        _: &Collider3D,
        _: Option<&ColliderProps3D>,
        _: Option<&Layers3D>,
        _: Option<Vec3>,
        _: &CollisionMatrix3D,
    ) {
        unreachable!()
    }

    fn remove_body(&mut self, _: Entity) {
        unreachable!()
    }

    fn remove_collider(&mut self, _: Entity) {
        unreachable!()
    }

    fn cleanup_dead(&mut self, _: &mut dyn Iterator<Item = Entity>) {
        unreachable!()
    }

    fn has_body(&self, _: Entity) -> bool {
        unreachable!()
    }

    fn has_collider(&self, _: Entity) -> bool {
        unreachable!()
    }

    fn has_joint(&self, _: Entity) -> bool {
        unreachable!()
    }

    fn body_count(&self) -> usize {
        unreachable!()
    }

    fn collider_count(&self) -> usize {
        unreachable!()
    }

    fn joint_count(&self) -> usize {
        unreachable!()
    }

    fn tracked_entities(&self) -> Vec<Entity> {
        unreachable!()
    }

    fn get_velocity(&self, _: Entity) -> Option<Vec3> {
        unreachable!()
    }

    fn get_angular_velocity(&self, _: Entity) -> Option<Vec3> {
        unreachable!()
    }

    fn set_velocity(&mut self, _: Entity, _: Vec3) {
        unreachable!()
    }

    fn set_angular_velocity(&mut self, _: Entity, _: Vec3) {
        unreachable!()
    }

    fn get_mass(&self, _: Entity) -> Option<f32> {
        unreachable!()
    }

    fn is_sleeping(&self, _: Entity) -> Option<bool> {
        unreachable!()
    }

    fn wake_up(&mut self, _: Entity) {
        unreachable!()
    }

    fn sleep(&mut self, _: Entity) {
        unreachable!()
    }

    fn center_of_mass(&self, _: Entity) -> Option<Vec3> {
        unreachable!()
    }

    fn move_position(&mut self, _: Entity, _: Vec3) {
        unreachable!()
    }

    fn move_rotation(&mut self, _: Entity, _: Quat) {
        unreachable!()
    }

    fn body_pose(&self, _: Entity) -> Option<(Vec3, Quat)> {
        unreachable!()
    }

    fn apply_force_entry(&mut self, _: &ForceEntry3D) {
        unreachable!()
    }

    fn step(&mut self, _: &PhysicsConfig3D) {
        unreachable!()
    }

    fn sync_joint(&mut self, _: Entity, _: Entity, _: Entity, _: &Joint3D) {
        unreachable!()
    }

    fn joint_break_magnitudes(&self, _: Entity, _: f32) -> Option<(f32, f32)> {
        unreachable!()
    }

    fn remove_joint(&mut self, _: Entity) {
        unreachable!()
    }

    fn drain_collision_events(&mut self) -> Vec<CollisionEvent3D> {
        unreachable!()
    }

    fn drain_trigger_events(&mut self) -> Vec<TriggerEvent3D> {
        unreachable!()
    }

    fn collision_events(&self) -> &[CollisionEvent3D] {
        unreachable!()
    }

    fn trigger_events(&self) -> &[TriggerEvent3D] {
        unreachable!()
    }

    fn raycast_query(
        &self,
        _: Vec3,
        _: Vec3,
        _: f32,
        _: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        unreachable!()
    }

    fn raycast_all(&self, _: Vec3, _: Vec3, _: f32, _: u32) -> Vec<PhysicsHit3D> {
        unreachable!()
    }

    fn raycast_all_query(
        &self,
        _: Vec3,
        _: Vec3,
        _: f32,
        _: PhysicsQueryFilter3D,
    ) -> Vec<PhysicsHit3D> {
        unreachable!()
    }

    fn shapecast(
        &self,
        _: &QueryShape3D,
        _: Vec3,
        _: Vec3,
        _: f32,
        _: u32,
    ) -> Option<PhysicsHit3D> {
        unreachable!()
    }

    fn shapecast_query(
        &self,
        _: &QueryShape3D,
        _: Vec3,
        _: Quat,
        _: Vec3,
        _: f32,
        _: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        unreachable!()
    }

    fn depenetration(&self, _: &QueryShape3D, _: Vec3, _: Quat, _: f32, _: u32) -> Vec3 {
        unreachable!()
    }

    fn overlap_sphere(&self, _: Vec3, _: f32, _: u32) -> Vec<OverlapHit3D> {
        unreachable!()
    }

    fn overlap_sphere_query(&self, _: Vec3, _: f32, _: PhysicsQueryFilter3D) -> Vec<OverlapHit3D> {
        unreachable!()
    }

    fn overlap_box(&self, _: Vec3, _: Vec3, _: Quat, _: u32) -> Vec<OverlapHit3D> {
        unreachable!()
    }

    fn overlap_box_query(
        &self,
        _: Vec3,
        _: Vec3,
        _: Quat,
        _: PhysicsQueryFilter3D,
    ) -> Vec<OverlapHit3D> {
        unreachable!()
    }

    fn overlap_capsule_query(
        &self,
        _: Vec3,
        _: f32,
        _: f32,
        _: Quat,
        _: PhysicsQueryFilter3D,
    ) -> Vec<OverlapHit3D> {
        unreachable!()
    }

    fn point_inside(&self, _: Vec3, _: u32) -> Vec<OverlapHit3D> {
        unreachable!()
    }
}
