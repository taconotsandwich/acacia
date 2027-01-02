//! Cross-crate engine plumbing for `acacia-physics2d`.
//!
//! Pure `check_*` and infallible `apply_*` write helpers keep Rust setters and
//! C ABI exports enforcing the same validation rules without side effects.

use acacia_core::engine::ToGlam;
use acacia_core::{BVec2, BodyType, Entity, PhysicsEventPhase, Vector2};
use acacia_physics_core::RigidbodyError;
use smallvec::SmallVec;

use crate::components::{Collider2D, ColliderShape2D, Interpolation, Rigidbody2D, WorldId2D};
use crate::events::{CollisionEvent2D, ContactPoint2D, JointBrokenEvent2D, TriggerEvent2D};
use crate::queries::{PhysicsHit2D, PhysicsOverlap2D};
use crate::resources::{PhysicsSettings2D, PhysicsWorlds2D};

/// Fewest points an edge shape needs: one segment.
pub const EDGE_MIN_POINTS: usize = 2;

/// Whether `points` form a usable edge polyline: at least [`EDGE_MIN_POINTS`]
/// points, every coordinate finite. The C ABI and the backend both apply this
/// rule.
pub fn is_valid_edge(points: &[Vector2]) -> bool {
    points.len() >= EDGE_MIN_POINTS && points.iter().all(|point| point.is_finite())
}

pub fn check_set_gravity_scale(_current: &Rigidbody2D, value: f32) -> Result<f32, RigidbodyError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(RigidbodyError::InvalidGravityScale(value))
    }
}

pub fn apply_set_gravity_scale(target: &mut Rigidbody2D, value: f32) {
    target.gravity_scale = value;
}

pub fn check_set_linear_damping(_current: &Rigidbody2D, value: f32) -> Result<f32, RigidbodyError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(RigidbodyError::InvalidLinearDamping(value))
    }
}

pub fn apply_set_linear_damping(target: &mut Rigidbody2D, value: f32) {
    target.linear_damping = value;
}

pub fn check_set_angular_damping(_current: &Rigidbody2D, value: f32) -> Result<f32, RigidbodyError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(RigidbodyError::InvalidAngularDamping(value))
    }
}

pub fn apply_set_angular_damping(target: &mut Rigidbody2D, value: f32) {
    target.angular_damping = value;
}

pub fn check_set_mass_override(_current: &Rigidbody2D, value: Option<f32>) -> Result<Option<f32>, RigidbodyError> {
    match value {
        None => Ok(None),
        Some(mass) if mass.is_finite() && mass > 0.0 => Ok(Some(mass)),
        Some(mass) => Err(RigidbodyError::InvalidMassOverride(mass)),
    }
}

pub fn apply_set_mass_override(target: &mut Rigidbody2D, value: Option<f32>) {
    target.mass_override = value;
}

/// Give `target` the shape `shape`, which the caller has checked or built
/// itself. The backend warns about one it cannot represent.
pub fn apply_set_collider_shape(target: &mut Collider2D, shape: ColliderShape2D) {
    acacia_physics_core::engine::apply_set_shape(target, shape);
}

pub fn apply_set_body_type(target: &mut Rigidbody2D, value: BodyType) {
    target.set_body_type(value);
}

pub fn apply_set_freeze_rotation(target: &mut Rigidbody2D, value: bool) {
    target.set_freeze_rotation(value);
}

pub fn apply_set_freeze_position(target: &mut Rigidbody2D, value: BVec2) {
    target.set_freeze_position(value);
}

pub fn apply_set_ccd_enabled(target: &mut Rigidbody2D, value: bool) {
    target.set_ccd_enabled(value);
}

pub fn apply_set_world_id(target: &mut Rigidbody2D, value: u32) {
    target.set_world_id(value);
}

pub fn apply_set_interpolation(target: &mut Rigidbody2D, value: Interpolation) {
    target.set_interpolation(value);
}

pub fn check_set_rigidbody_2d(current: &Rigidbody2D, next: Rigidbody2D) -> Result<Rigidbody2D, RigidbodyError> {
    check_set_gravity_scale(current, next.gravity_scale())?;
    check_set_linear_damping(current, next.linear_damping())?;
    check_set_angular_damping(current, next.angular_damping())?;
    check_set_mass_override(current, next.mass_override())?;
    Ok(next)
}

pub fn apply_set_rigidbody_2d(target: &mut Rigidbody2D, next: Rigidbody2D) {
    *target = next;
}

/// Construct a [`CollisionEvent2D`] from backend contact storage without
/// exposing `smallvec` on the script API.
pub fn collision_event_2d(
    entity_a: Entity,
    entity_b: Entity,
    phase: PhysicsEventPhase,
    contacts: SmallVec<[ContactPoint2D; 4]>,
    total_normal_impulse: f32,
    total_tangent_impulse: f32,
    relative_velocity: Vector2,
) -> CollisionEvent2D {
    CollisionEvent2D::from_parts(
        entity_a,
        entity_b,
        phase,
        contacts,
        total_normal_impulse,
        total_tangent_impulse,
        relative_velocity,
    )
}

/// A [`TriggerEvent2D`]; only the engine builds one.
pub fn trigger_event_2d(entity_a: Entity, entity_b: Entity, phase: PhysicsEventPhase) -> TriggerEvent2D {
    TriggerEvent2D {
        entity_a,
        entity_b,
        phase,
    }
}

/// A [`JointBrokenEvent2D`]; only the engine builds one.
pub fn joint_broken_event_2d(
    joint_entity: Entity,
    body_a: Entity,
    body_b: Entity,
    breaking_force: f32,
    breaking_torque: f32,
) -> JointBrokenEvent2D {
    JointBrokenEvent2D {
        joint_entity,
        body_a,
        body_b,
        breaking_force,
        breaking_torque,
    }
}

/// A [`PhysicsHit2D`]; only the engine builds one.
pub fn physics_hit_2d(entity: Entity, point: Vector2, normal: Vector2, distance: f32) -> PhysicsHit2D {
    PhysicsHit2D {
        entity,
        point,
        normal,
        distance,
    }
}

/// A [`PhysicsOverlap2D`]; only the engine builds one.
pub fn physics_overlap_2d(entity: Entity) -> PhysicsOverlap2D {
    PhysicsOverlap2D { entity }
}

/// The gravity of 2D physics world `id`: the world's own once it exists. The
/// default world takes its gravity from the settings when it is created, so
/// until then it answers the settings' gravity; any other world answers
/// `None` until it exists.
///
/// The C ABI and the Rust script `Physics2D::gravity` both read gravity
/// here.
pub fn gravity_2d(
    worlds: Option<&PhysicsWorlds2D>,
    settings: Option<&PhysicsSettings2D>,
    id: WorldId2D,
) -> Option<Vector2> {
    worlds
        .and_then(|worlds| worlds.get(id))
        .map(|world| world.gravity)
        .or_else(|| {
            settings
                .filter(|_| id == WorldId2D::default())
                .map(|settings| settings.gravity)
        })
}

/// Set the gravity of 2D physics world `id`, creating the world. The default
/// world's gravity is also the gravity every world created later starts
/// with.
///
/// With [`apply_set_settings_gravity_2d`] this is what a gravity write does,
/// from the C ABI and from the Rust script `Physics2D::set_gravity`.
pub fn apply_set_gravity_2d(worlds: &mut PhysicsWorlds2D, id: WorldId2D, gravity: Vector2) {
    if id == WorldId2D::default() {
        worlds.default_gravity = gravity;
    }
    worlds.get_or_default(id).gravity = gravity;
}

/// Set the settings' gravity when `id` is the default world, whose gravity
/// the settings hold; the gravity of any other world leaves them as they are.
pub fn apply_set_settings_gravity_2d(settings: &mut PhysicsSettings2D, id: WorldId2D, gravity: Vector2) {
    if id == WorldId2D::default() {
        settings.gravity = gravity;
    }
}

/// Register the 2D previous-pose reader and teleport reset hook on `world` so
/// 2D renderers read [`crate::components::PrevWorldTransform2D`] for active
/// bodies whose [`Rigidbody2D::interpolation`] is [`Interpolation::Interpolate`],
/// and [`acacia_ecs::World::teleport_transform_2d`] resets interpolation and
/// backend body poses immediately.
pub fn register_previous_pose_reader_2d(world: &mut acacia_ecs::World) {
    acacia_ecs::engine::PreviousPoseReader2D::register::<Rigidbody2D, crate::components::PrevWorldTransform2D>(
        world,
        read_interpolated_prev_world_transform_2d,
        poll_previous_pose_changes_2d,
    );
    acacia_ecs::engine::TransformTeleportHooks::<acacia_ecs::WorldTransform2D>::register::<
        crate::components::PrevWorldTransform2D,
    >(world, reset_physics_2d_on_teleport);
}

fn reset_physics_2d_on_teleport(world: &mut acacia_ecs::World, poses: &[(Entity, acacia_ecs::WorldTransform2D)]) {
    let mut updates: Vec<(
        Entity,
        Option<Rigidbody2D>,
        Option<crate::components::Collider2D>,
        acacia_ecs::WorldTransform2D,
    )> = Vec::new();
    for &(entity, pose) in poses {
        if let Some(mut prev) = world.get_component_mut::<crate::components::PrevWorldTransform2D>(entity) {
            prev.write_if_changed(crate::components::PrevWorldTransform2D {
                position: pose.position(),
                rotation: pose.rotation(),
                scale: pose.scale(),
            });
        }
        let rb = world.get_component::<Rigidbody2D>(entity).map(|rb| *rb);
        let collider = world
            .get_component::<crate::components::Collider2D>(entity)
            .map(|c| c.clone());
        if rb.is_some() || collider.is_some() {
            updates.push((entity, rb, collider, pose));
        }
    }
    if updates.is_empty() {
        return;
    }
    let Some(mut worlds) = world.get_resource_mut::<crate::resources::PhysicsWorlds2D>() else {
        return;
    };
    for (entity, rb, collider, pose) in updates {
        if let Some(rb) = rb {
            if let Some(physics_world) = worlds.get_mut(crate::components::WorldId2D(rb.world_id()))
                && physics_world.has_body(entity)
            {
                physics_world.sync_entity(entity, &rb, pose.position(), pose.rotation(), collider.as_ref());
            }
        } else if let Some(collider) = collider
            && let Some(physics_world) = worlds.get_mut(crate::components::WorldId2D(0))
            && physics_world.has_body(entity)
        {
            physics_world.sync_bare_collider(entity, pose.position(), pose.rotation(), &collider);
        }
    }
}

fn read_interpolated_prev_world_transform_2d(
    world: &acacia_ecs::World,
    entity: Entity,
) -> Option<acacia_ecs::WorldTransform2D> {
    let row =
        world.query_one::<(&Rigidbody2D, &crate::components::PrevWorldTransform2D), acacia_ecs::Active, ()>(entity)?;
    let (rb, prev) = row.get();
    (rb.interpolation() == Interpolation::Interpolate)
        .then(|| acacia_ecs::engine::world_transform_2d(prev.position.to_glam(), prev.rotation, prev.scale.to_glam()))
}

fn poll_previous_pose_changes_2d(
    world: &acacia_ecs::World,
    watch: &mut acacia_ecs::engine::PreviousPoseWatch2D,
) -> bool {
    let mut any = false;
    world.query_each_tracked::<Entity, acacia_ecs::Active, acacia_ecs::Added<Rigidbody2D>>(
        &mut watch.driver_added,
        |_| any = true,
    );
    world.query_each_tracked::<Entity, acacia_ecs::Active, acacia_ecs::Changed<Rigidbody2D>>(
        &mut watch.driver_changed,
        |_| any = true,
    );
    world.query_each_tracked::<Entity, acacia_ecs::Active, acacia_ecs::Added<crate::components::PrevWorldTransform2D>>(
        &mut watch.previous_added,
        |_| any = true,
    );
    world
        .query_each_tracked::<Entity, acacia_ecs::Active, acacia_ecs::Changed<crate::components::PrevWorldTransform2D>>(
            &mut watch.previous_changed,
            |_| any = true,
        );
    any
}

#[cfg(test)]
#[path = "tests/engine/mod.rs"]
mod tests;
