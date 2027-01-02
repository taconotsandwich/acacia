use acacia_core::engine::EntityBits;
use acacia_core::engine::ToGlam;
use std::any::Any;

use acacia_core::{Entity, Quaternion, Vector3};
use acacia_ecs::WorldTransform3D;
use acacia_physics3d::queries::PhysicsQueryFilter3D;
use acacia_physics3d::{
    Collider3D, ColliderShape3D, CollisionEvent3D, ForceEntry3D, Joint3D, PhysicsBackend3D, PhysicsHit3D,
    PhysicsLiveEntities, PhysicsOverlap3D, PhysicsSettings3D, Rigidbody3D, TriggerEvent3D,
};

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
        origin: Vector3,
        direction: Vector3,
        max_distance: f32,
        _: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        assert!(
            direction.to_glam().abs_diff_eq((-Vector3::UNIT_Y).to_glam(), 1e-6),
            "{direction}"
        );
        let height = if origin.x < self.split_x { self.left } else { self.right }?;
        let distance = (height - origin.y) / direction.y;
        (0.0..=max_distance).contains(&distance).then(|| {
            acacia_physics3d::engine::physics_hit_3d(
                Entity::new(1, 1),
                origin + direction * distance,
                Vector3::UNIT_Y,
                distance,
            )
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
        _: &WorldTransform3D,
        _: Option<&Collider3D>,
        _: &PhysicsSettings3D,
    ) {
        unreachable!()
    }

    fn rebuild_collider(&mut self, _: Entity, _: &Collider3D, _: bool) -> bool {
        unreachable!()
    }

    fn sync_child_collider(&mut self, _: Entity, _: Entity, _: &Collider3D, _: Option<Vector3>) {
        unreachable!()
    }

    fn remove_body(&mut self, _: Entity) {
        unreachable!()
    }

    fn remove_collider(&mut self, _: Entity) {
        unreachable!()
    }

    fn cleanup_dead(&mut self, _: &PhysicsLiveEntities) {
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

    fn linear_velocity(&self, _: Entity) -> Option<Vector3> {
        unreachable!()
    }

    fn angular_velocity(&self, _: Entity) -> Option<Vector3> {
        unreachable!()
    }

    fn set_linear_velocity(&mut self, _: Entity, _: Vector3) {
        unreachable!()
    }

    fn set_angular_velocity(&mut self, _: Entity, _: Vector3) {
        unreachable!()
    }

    fn mass(&self, _: Entity) -> Option<f32> {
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

    fn center_of_mass(&self, _: Entity) -> Option<Vector3> {
        unreachable!()
    }

    fn move_position(&mut self, _: Entity, _: Vector3) {
        unreachable!()
    }

    fn move_rotation(&mut self, _: Entity, _: Quaternion) {
        unreachable!()
    }

    fn body_pose(&self, _: Entity) -> Option<(Vector3, Quaternion)> {
        unreachable!()
    }

    fn apply_force_entry(&mut self, _: &ForceEntry3D) {
        unreachable!()
    }

    fn step(&mut self, _: &PhysicsSettings3D) {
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

    fn raycast_all(&self, _: Vector3, _: Vector3, _: f32, _: PhysicsQueryFilter3D) -> Vec<PhysicsHit3D> {
        unreachable!()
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
        unreachable!()
    }

    fn depenetration(
        &self,
        _: &ColliderShape3D,
        _: Vector3,
        _: Quaternion,
        _: f32,
        _: PhysicsQueryFilter3D,
    ) -> Vector3 {
        unreachable!()
    }

    fn overlap_sphere(&self, _: Vector3, _: f32, _: PhysicsQueryFilter3D) -> Vec<PhysicsOverlap3D> {
        unreachable!()
    }

    fn overlap_box(&self, _: Vector3, _: Vector3, _: Quaternion, _: PhysicsQueryFilter3D) -> Vec<PhysicsOverlap3D> {
        unreachable!()
    }

    fn overlap_capsule(
        &self,
        _: Vector3,
        _: f32,
        _: f32,
        _: Quaternion,
        _: PhysicsQueryFilter3D,
    ) -> Vec<PhysicsOverlap3D> {
        unreachable!()
    }

    fn point_inside(&self, _: Vector3, _: PhysicsQueryFilter3D) -> Vec<PhysicsOverlap3D> {
        unreachable!()
    }
}
