//! [`Physics2D`], the Rust script twin of the C# `Physics2D` static class:
//! each 2D physics world's gravity and its scene queries, the world named by
//! the `world_id` every function takes after the context (`0` is the default
//! world).
//!
//! Each function reaches the worlds only through the `ScriptCtx` by-name
//! resource API, never through a type id of the calling image, so it holds in
//! a script plugin as in the host. A declared-access script declares
//! `call_read(Physics2D)` to call the functions that take `&ScriptCtx`, and
//! `call_write(Physics2D)` to call `set_gravity` too: [`CallAccess`] says what
//! they reach. The queries read `PhysicsWorlds2D`, `gravity` reads
//! `PhysicsWorlds2D` and `PhysicsSettings2D`, and `set_gravity` writes both.
//!
//! Gravity follows [`gravity_2d`] and [`apply_set_gravity_2d`], the rules the
//! C ABI follows. A query of a world that does not exist answers as the C ABI
//! answers C#: no hit, no overlap, `false`.

use acacia_core::Vector2;
use acacia_physics_core::PhysicsError;
use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::ScriptCtx;
use acacia_script_host::registry::records::{CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE, LayoutClaim};

use crate::engine::{apply_set_gravity_2d, apply_set_settings_gravity_2d, gravity_2d};
use crate::{
    ColliderShape2D, PhysicsHit2D, PhysicsOverlap2D, PhysicsQueryFilter2D, PhysicsSettings2D, PhysicsWorld2D,
    PhysicsWorlds2D, WorldId2D,
};

/// The 2D physics worlds as a script reaches them: gravity and the scene
/// queries.
pub struct Physics2D;

impl CallAccess for Physics2D {
    const READ: &'static [LayoutClaim] = &[
        layout_claim::<PhysicsWorlds2D>("PhysicsWorlds2D", CLAIM_AXIS_RESOURCE_READ),
        layout_claim::<PhysicsSettings2D>("PhysicsSettings2D", CLAIM_AXIS_RESOURCE_READ),
    ];
    const WRITE: &'static [LayoutClaim] = &[
        layout_claim::<PhysicsWorlds2D>("PhysicsWorlds2D", CLAIM_AXIS_RESOURCE_WRITE),
        layout_claim::<PhysicsSettings2D>("PhysicsSettings2D", CLAIM_AXIS_RESOURCE_WRITE),
    ];
}

impl Physics2D {
    /// The gravity of world `world_id`, or `None` when it does not exist. The
    /// default world answers the physics settings' gravity until it exists.
    pub fn gravity(ctx: &ScriptCtx<'_>, world_id: u32) -> Option<Vector2> {
        let worlds = ctx.resource::<PhysicsWorlds2D>();
        let settings = ctx.resource::<PhysicsSettings2D>();
        gravity_2d(worlds.as_deref(), settings.as_deref(), WorldId2D(world_id))
    }

    /// Set the gravity of world `world_id`, creating the world. The default
    /// world's gravity is also written to the physics settings and is the
    /// gravity every world created later starts with. Refuses a gravity that
    /// is not finite, and fails when there are no physics worlds.
    pub fn set_gravity(ctx: &mut ScriptCtx<'_>, world_id: u32, gravity: Vector2) -> Result<(), PhysicsError> {
        if !gravity.is_finite() {
            return Err(PhysicsError::NotFinite("gravity"));
        }
        let id = WorldId2D(world_id);
        let mut worlds = ctx
            .resource_mut::<PhysicsWorlds2D>()
            .ok_or(PhysicsError::MissingPhysicsWorld)?;
        apply_set_gravity_2d(&mut worlds, id, gravity);
        drop(worlds);
        if let Some(mut settings) = ctx.resource_mut::<PhysicsSettings2D>() {
            apply_set_settings_gravity_2d(&mut settings, id, gravity);
        }
        Ok(())
    }

    /// The closest collider a ray from `origin` along `direction` hits within
    /// `max_distance`, or `None`.
    pub fn raycast(
        ctx: &ScriptCtx<'_>,
        world_id: u32,
        origin: Vector2,
        direction: Vector2,
        max_distance: f32,
        filter: PhysicsQueryFilter2D,
    ) -> Option<PhysicsHit2D> {
        query(ctx, world_id, |world| {
            world.raycast(origin, direction, max_distance, filter)
        })
    }

    /// Every collider a ray from `origin` along `direction` hits within
    /// `max_distance`, closest first.
    pub fn raycast_all(
        ctx: &ScriptCtx<'_>,
        world_id: u32,
        origin: Vector2,
        direction: Vector2,
        max_distance: f32,
        filter: PhysicsQueryFilter2D,
    ) -> Vec<PhysicsHit2D> {
        query(ctx, world_id, |world| {
            world.raycast_all(origin, direction, max_distance, filter)
        })
    }

    /// The closest collider a circle of `radius` cast from `origin` along
    /// `direction` hits within `max_distance`, or `None`.
    pub fn circle_cast(
        ctx: &ScriptCtx<'_>,
        world_id: u32,
        origin: Vector2,
        radius: f32,
        direction: Vector2,
        max_distance: f32,
        filter: PhysicsQueryFilter2D,
    ) -> Option<PhysicsHit2D> {
        query(ctx, world_id, |world| {
            world.circle_cast(origin, radius, direction, max_distance, filter)
        })
    }

    /// The closest collider a box of `half_extents` at `center`, turned by
    /// `angle` radians, hits when cast along `direction` within
    /// `max_distance`, or `None`.
    #[allow(clippy::too_many_arguments)]
    pub fn box_cast(
        ctx: &ScriptCtx<'_>,
        world_id: u32,
        center: Vector2,
        half_extents: Vector2,
        angle: f32,
        direction: Vector2,
        max_distance: f32,
        filter: PhysicsQueryFilter2D,
    ) -> Option<PhysicsHit2D> {
        query(ctx, world_id, |world| {
            world.box_cast(center, half_extents, angle, direction, max_distance, filter)
        })
    }

    /// The closest collider `shape` at `origin`, turned by `angle` radians,
    /// hits when cast along `direction` within `max_distance`, or `None`.
    #[allow(clippy::too_many_arguments)]
    pub fn shape_cast(
        ctx: &ScriptCtx<'_>,
        world_id: u32,
        shape: &ColliderShape2D,
        origin: Vector2,
        angle: f32,
        direction: Vector2,
        max_distance: f32,
        filter: PhysicsQueryFilter2D,
    ) -> Option<PhysicsHit2D> {
        query(ctx, world_id, |world| {
            world.shape_cast(shape, origin, angle, direction, max_distance, filter)
        })
    }

    /// The smallest move that pushes `shape` at `origin`, turned by `angle`
    /// radians, out of every collider it overlaps, keeping `skin_width` of
    /// clearance; `None` when the world does not exist.
    pub fn depenetration(
        ctx: &ScriptCtx<'_>,
        world_id: u32,
        shape: &ColliderShape2D,
        origin: Vector2,
        angle: f32,
        skin_width: f32,
        filter: PhysicsQueryFilter2D,
    ) -> Option<Vector2> {
        query(ctx, world_id, |world| {
            Some(world.depenetration(shape, origin, angle, skin_width, filter))
        })
    }

    /// Whether any collider overlaps a circle of `radius` at `center`.
    pub fn check_circle(
        ctx: &ScriptCtx<'_>,
        world_id: u32,
        center: Vector2,
        radius: f32,
        filter: PhysicsQueryFilter2D,
    ) -> bool {
        query(ctx, world_id, |world| world.check_circle(center, radius, filter))
    }

    /// Whether any collider overlaps a box of `half_extents` at `center`,
    /// turned by `angle` radians.
    pub fn check_box(
        ctx: &ScriptCtx<'_>,
        world_id: u32,
        center: Vector2,
        half_extents: Vector2,
        angle: f32,
        filter: PhysicsQueryFilter2D,
    ) -> bool {
        query(ctx, world_id, |world| {
            world.check_box(center, half_extents, angle, filter)
        })
    }

    /// Whether any collider contains `point`.
    pub fn check_point(ctx: &ScriptCtx<'_>, world_id: u32, point: Vector2, filter: PhysicsQueryFilter2D) -> bool {
        query(ctx, world_id, |world| world.check_point(point, filter))
    }

    /// Every collider overlapping a circle of `radius` at `center`.
    pub fn overlap_circle(
        ctx: &ScriptCtx<'_>,
        world_id: u32,
        center: Vector2,
        radius: f32,
        filter: PhysicsQueryFilter2D,
    ) -> Vec<PhysicsOverlap2D> {
        query(ctx, world_id, |world| world.overlap_circle(center, radius, filter))
    }

    /// Every collider overlapping a box of `half_extents` at `center`, turned
    /// by `angle` radians.
    pub fn overlap_box(
        ctx: &ScriptCtx<'_>,
        world_id: u32,
        center: Vector2,
        half_extents: Vector2,
        angle: f32,
        filter: PhysicsQueryFilter2D,
    ) -> Vec<PhysicsOverlap2D> {
        query(ctx, world_id, |world| {
            world.overlap_box(center, half_extents, angle, filter)
        })
    }

    /// Every collider containing `point`.
    pub fn point_inside(
        ctx: &ScriptCtx<'_>,
        world_id: u32,
        point: Vector2,
        filter: PhysicsQueryFilter2D,
    ) -> Vec<PhysicsOverlap2D> {
        query(ctx, world_id, |world| world.point_inside(point, filter))
    }
}

/// `run` over world `world_id`, or `R`'s default (no hit, no overlap,
/// `false`) when the world does not exist.
fn query<R: Default>(ctx: &ScriptCtx<'_>, world_id: u32, run: impl FnOnce(&PhysicsWorld2D) -> R) -> R {
    ctx.resource::<PhysicsWorlds2D>()
        .and_then(|worlds| worlds.get(WorldId2D(world_id)).map(run))
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "tests/script_world/mod.rs"]
mod tests;
