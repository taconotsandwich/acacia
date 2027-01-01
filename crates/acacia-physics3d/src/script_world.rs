//! [`Physics3D`], the Rust script twin of the C# `Physics3D` static class:
//! the world's gravity, the debug drawing switches and the scene queries.
//!
//! Each function reaches the world only through the `ScriptCtx` by-name
//! resource API, never through a type id of the calling image, so it holds in
//! a script plugin as in the host. A declared-access script declares
//! `call_read(Physics3D)` to call the functions that take `&ScriptCtx`, and
//! `call_write(Physics3D)` to call the setters too: [`CallAccess`] says what
//! they reach. The queries read `PhysicsWorld3D` and `PhysicsSettings3D`,
//! gravity reads or writes `PhysicsSettings3D`, and the debug switches read or
//! write `PhysicsDebugConfig`.
//!
//! A query resolves its filter's [`QueryTriggerMode3D::UseGlobal`] with
//! [`resolve_query_filter_3d`], the rule the C ABI applies. With no
//! `PhysicsWorld3D` a query answers as the C ABI answers C#: no hit, no
//! overlap, `false`.
//!
//! [`QueryTriggerMode3D::UseGlobal`]: crate::QueryTriggerMode3D::UseGlobal

use acacia_core::{Quaternion, Vector3};
use acacia_physics_core::PhysicsError;
use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::ScriptCtx;
use acacia_script_host::registry::records::{CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE, LayoutClaim};

use crate::engine::resolve_query_filter_3d;
use crate::{
    ColliderShape3D, PhysicsDebugConfig, PhysicsDebugFlags, PhysicsHit3D, PhysicsOverlap3D, PhysicsQueryFilter3D,
    PhysicsSettings3D, PhysicsWorld3D,
};

/// The 3D physics world as a script reaches it: gravity, debug drawing and
/// the scene queries.
pub struct Physics3D;

impl CallAccess for Physics3D {
    const READ: &'static [LayoutClaim] = &[
        layout_claim::<PhysicsWorld3D>("PhysicsWorld3D", CLAIM_AXIS_RESOURCE_READ),
        layout_claim::<PhysicsSettings3D>("PhysicsSettings3D", CLAIM_AXIS_RESOURCE_READ),
        layout_claim::<PhysicsDebugConfig>("PhysicsDebugConfig", CLAIM_AXIS_RESOURCE_READ),
    ];
    const WRITE: &'static [LayoutClaim] = &[
        layout_claim::<PhysicsSettings3D>("PhysicsSettings3D", CLAIM_AXIS_RESOURCE_WRITE),
        layout_claim::<PhysicsDebugConfig>("PhysicsDebugConfig", CLAIM_AXIS_RESOURCE_WRITE),
    ];
}

impl Physics3D {
    /// The gravity of the 3D physics world, or `None` when there are no
    /// physics settings.
    pub fn gravity(ctx: &ScriptCtx<'_>) -> Option<Vector3> {
        ctx.resource::<PhysicsSettings3D>().map(|settings| settings.gravity)
    }

    /// Set the gravity of the 3D physics world. Refuses a gravity that is
    /// not finite, and fails when there are no physics settings.
    pub fn set_gravity(ctx: &mut ScriptCtx<'_>, gravity: Vector3) -> Result<(), PhysicsError> {
        if !gravity.is_finite() {
            return Err(PhysicsError::NotFinite("gravity"));
        }
        ctx.resource_mut::<PhysicsSettings3D>()
            .ok_or(PhysicsError::MissingPhysicsWorld)?
            .gravity = gravity;
        Ok(())
    }

    /// Whether the physics debug shapes are drawn; `false` when there is no
    /// debug configuration.
    pub fn debug_draw(ctx: &ScriptCtx<'_>) -> bool {
        ctx.resource::<PhysicsDebugConfig>()
            .is_some_and(|config| config.enabled)
    }

    /// Turn the physics debug drawing on or off. Nothing is written when
    /// there is no debug configuration.
    pub fn set_debug_draw(ctx: &mut ScriptCtx<'_>, enabled: bool) {
        if let Some(mut config) = ctx.resource_mut::<PhysicsDebugConfig>() {
            config.enabled = enabled;
        }
    }

    /// The categories the physics debug drawing draws; the default
    /// configuration's when there is no debug configuration.
    pub fn debug_flags(ctx: &ScriptCtx<'_>) -> PhysicsDebugFlags {
        ctx.resource::<PhysicsDebugConfig>()
            .map_or_else(|| PhysicsDebugConfig::default().flags, |config| config.flags)
    }

    /// Set the categories the physics debug drawing draws. Nothing is written
    /// when there is no debug configuration.
    pub fn set_debug_flags(ctx: &mut ScriptCtx<'_>, flags: PhysicsDebugFlags) {
        if let Some(mut config) = ctx.resource_mut::<PhysicsDebugConfig>() {
            config.flags = flags;
        }
    }

    /// The closest collider a ray from `origin` along `direction` hits within
    /// `max_distance`, or `None`.
    pub fn raycast(
        ctx: &ScriptCtx<'_>,
        origin: Vector3,
        direction: Vector3,
        max_distance: f32,
        filter: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        query(ctx, filter, |world, filter| {
            world.raycast(origin, direction, max_distance, filter)
        })
    }

    /// Every collider a ray from `origin` along `direction` hits within
    /// `max_distance`, closest first.
    pub fn raycast_all(
        ctx: &ScriptCtx<'_>,
        origin: Vector3,
        direction: Vector3,
        max_distance: f32,
        filter: PhysicsQueryFilter3D,
    ) -> Vec<PhysicsHit3D> {
        query(ctx, filter, |world, filter| {
            world.raycast_all(origin, direction, max_distance, filter)
        })
    }

    /// The closest collider a sphere of `radius` cast from `origin` along
    /// `direction` hits within `max_distance`, or `None`.
    pub fn sphere_cast(
        ctx: &ScriptCtx<'_>,
        origin: Vector3,
        radius: f32,
        direction: Vector3,
        max_distance: f32,
        filter: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        query(ctx, filter, |world, filter| {
            world.sphere_cast(origin, radius, direction, max_distance, filter)
        })
    }

    /// The closest collider a capsule at `center`, turned by `rotation`, hits
    /// when cast along `direction` within `max_distance`, or `None`.
    #[allow(clippy::too_many_arguments)]
    pub fn capsule_cast(
        ctx: &ScriptCtx<'_>,
        center: Vector3,
        half_height: f32,
        radius: f32,
        rotation: Quaternion,
        direction: Vector3,
        max_distance: f32,
        filter: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        query(ctx, filter, |world, filter| {
            world.capsule_cast(center, half_height, radius, rotation, direction, max_distance, filter)
        })
    }

    /// The closest collider a box of `half_extents` at `center`, turned by
    /// `rotation`, hits when cast along `direction` within `max_distance`, or
    /// `None`.
    pub fn box_cast(
        ctx: &ScriptCtx<'_>,
        center: Vector3,
        half_extents: Vector3,
        rotation: Quaternion,
        direction: Vector3,
        max_distance: f32,
        filter: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        query(ctx, filter, |world, filter| {
            world.box_cast(center, half_extents, rotation, direction, max_distance, filter)
        })
    }

    /// The closest collider `shape` at `origin`, turned by `rotation`, hits
    /// when cast along `direction` within `max_distance`, or `None`.
    pub fn shape_cast(
        ctx: &ScriptCtx<'_>,
        shape: &ColliderShape3D,
        origin: Vector3,
        rotation: Quaternion,
        direction: Vector3,
        max_distance: f32,
        filter: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        query(ctx, filter, |world, filter| {
            world.shape_cast(shape, origin, rotation, direction, max_distance, filter)
        })
    }

    /// Whether any collider overlaps a sphere of `radius` at `center`.
    pub fn check_sphere(ctx: &ScriptCtx<'_>, center: Vector3, radius: f32, filter: PhysicsQueryFilter3D) -> bool {
        query(ctx, filter, |world, filter| world.check_sphere(center, radius, filter))
    }

    /// Whether any collider overlaps a capsule at `center`, turned by
    /// `rotation`.
    pub fn check_capsule(
        ctx: &ScriptCtx<'_>,
        center: Vector3,
        half_height: f32,
        radius: f32,
        rotation: Quaternion,
        filter: PhysicsQueryFilter3D,
    ) -> bool {
        query(ctx, filter, |world, filter| {
            world.check_capsule(center, half_height, radius, rotation, filter)
        })
    }

    /// Whether any collider overlaps a box of `half_extents` at `center`,
    /// turned by `rotation`.
    pub fn check_box(
        ctx: &ScriptCtx<'_>,
        center: Vector3,
        half_extents: Vector3,
        rotation: Quaternion,
        filter: PhysicsQueryFilter3D,
    ) -> bool {
        query(ctx, filter, |world, filter| {
            world.check_box(center, half_extents, rotation, filter)
        })
    }

    /// Whether any collider contains `point`.
    pub fn check_point(ctx: &ScriptCtx<'_>, point: Vector3, filter: PhysicsQueryFilter3D) -> bool {
        query(ctx, filter, |world, filter| world.check_point(point, filter))
    }

    /// Every collider overlapping a sphere of `radius` at `center`.
    pub fn overlap_sphere(
        ctx: &ScriptCtx<'_>,
        center: Vector3,
        radius: f32,
        filter: PhysicsQueryFilter3D,
    ) -> Vec<PhysicsOverlap3D> {
        query(ctx, filter, |world, filter| {
            world.overlap_sphere(center, radius, filter)
        })
    }

    /// Every collider overlapping a capsule at `center`, turned by
    /// `rotation`.
    pub fn overlap_capsule(
        ctx: &ScriptCtx<'_>,
        center: Vector3,
        half_height: f32,
        radius: f32,
        rotation: Quaternion,
        filter: PhysicsQueryFilter3D,
    ) -> Vec<PhysicsOverlap3D> {
        query(ctx, filter, |world, filter| {
            world.overlap_capsule(center, half_height, radius, rotation, filter)
        })
    }

    /// Every collider overlapping a box of `half_extents` at `center`, turned
    /// by `rotation`.
    pub fn overlap_box(
        ctx: &ScriptCtx<'_>,
        center: Vector3,
        half_extents: Vector3,
        rotation: Quaternion,
        filter: PhysicsQueryFilter3D,
    ) -> Vec<PhysicsOverlap3D> {
        query(ctx, filter, |world, filter| {
            world.overlap_box(center, half_extents, rotation, filter)
        })
    }

    /// Every collider containing `point`.
    pub fn point_inside(ctx: &ScriptCtx<'_>, point: Vector3, filter: PhysicsQueryFilter3D) -> Vec<PhysicsOverlap3D> {
        query(ctx, filter, |world, filter| world.point_inside(point, filter))
    }

    /// The smallest move that pushes `shape` at `origin`, turned by
    /// `rotation`, out of every collider it overlaps, keeping `skin_width`
    /// of clearance; `None` when there is no physics world.
    pub fn depenetration(
        ctx: &ScriptCtx<'_>,
        shape: &ColliderShape3D,
        origin: Vector3,
        rotation: Quaternion,
        skin_width: f32,
        filter: PhysicsQueryFilter3D,
    ) -> Option<Vector3> {
        query(ctx, filter, |world, filter| {
            Some(world.depenetration(shape, origin, rotation, skin_width, filter))
        })
    }
}

/// `run` over the 3D physics world with `filter` resolved by
/// [`resolve_query_filter_3d`] against the physics settings, or `R`'s default
/// (no hit, no overlap, `false`) when there is no physics world.
fn query<R: Default>(
    ctx: &ScriptCtx<'_>,
    filter: PhysicsQueryFilter3D,
    run: impl FnOnce(&PhysicsWorld3D, PhysicsQueryFilter3D) -> R,
) -> R {
    let Some(world) = ctx.resource::<PhysicsWorld3D>() else {
        return R::default();
    };
    let settings = ctx.resource::<PhysicsSettings3D>();
    run(&world, resolve_query_filter_3d(filter, settings.as_deref()))
}

#[cfg(test)]
#[path = "tests/script_world/mod.rs"]
mod tests;
