//! The `Camera3D` calls of a Rust script that read or write world state
//! through [`ScriptCtx`].
//!
//! A declared script declares `call_read(Camera3D)` for read calls (`main`,
//! `overlay_stack`, `current_exposure_ev100`, `is_converged`) and
//! `call_write(Camera3D)` for mutating calls (`cut`, `add_overlay`,
//! `remove_overlay`, `set_overlay_stack`, `clear_overlay_stack`).

use acacia_app::Time;
use acacia_core::Entity;
use acacia_ecs::WorldTransform3D;
use acacia_gpu::RuntimeRenderTextureRegistry;
use acacia_render::camera::CameraRenderType;
use acacia_render::render_texture_asset::AssetTargets;
use acacia_render::settings::AcaciaRenderPipelineAsset;
use acacia_render::{ViewHistoryStore, camera_is_converged};
use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::ScriptCtx;
use acacia_script_host::registry::records::{
    CLAIM_AXIS_COMPONENT_READ, CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE, LayoutClaim,
};
use acacia_zone::Zones;

use super::{Camera3D, Camera3DError, CameraOverlayStack};
use crate::camera_selection3d::{ExclusiveCamera3D, main_camera_3d};
use crate::exposure::{AutomaticExposure, camera_3d_exposure};

impl CallAccess for Camera3D {
    const READ: &'static [LayoutClaim] = &[
        layout_claim::<Camera3D>("Camera3D", CLAIM_AXIS_COMPONENT_READ),
        layout_claim::<WorldTransform3D>("WorldTransform3D", CLAIM_AXIS_COMPONENT_READ),
        layout_claim::<CameraOverlayStack>("CameraOverlayStack", CLAIM_AXIS_RESOURCE_READ),
        layout_claim::<ViewHistoryStore>("ViewHistoryStore", CLAIM_AXIS_RESOURCE_READ),
        layout_claim::<AutomaticExposure>("AutomaticExposure", CLAIM_AXIS_RESOURCE_READ),
        layout_claim::<AcaciaRenderPipelineAsset>("AcaciaRenderPipelineAsset", CLAIM_AXIS_RESOURCE_READ),
        layout_claim::<ExclusiveCamera3D>("ExclusiveCamera3D", CLAIM_AXIS_RESOURCE_READ),
        layout_claim::<RuntimeRenderTextureRegistry>("RuntimeRenderTextureRegistry", CLAIM_AXIS_RESOURCE_READ),
        layout_claim::<AssetTargets>("AssetTargets", CLAIM_AXIS_RESOURCE_READ),
        layout_claim::<Time>("Time", CLAIM_AXIS_RESOURCE_READ),
        layout_claim::<Zones>("Zones", CLAIM_AXIS_RESOURCE_READ),
    ];
    const WRITE: &'static [LayoutClaim] = &[
        layout_claim::<CameraOverlayStack>("CameraOverlayStack", CLAIM_AXIS_RESOURCE_WRITE),
        layout_claim::<ViewHistoryStore>("ViewHistoryStore", CLAIM_AXIS_RESOURCE_WRITE),
    ];
}

fn require_camera(ctx: &ScriptCtx<'_>, entity: Entity) -> Result<Camera3D, Camera3DError> {
    if !ctx.is_alive(entity) {
        return Err(Camera3DError::EntityDead);
    }
    ctx.get_on::<Camera3D>(entity)
        .map(|camera| camera.clone())
        .ok_or(Camera3DError::MissingCamera)
}

fn require_base_camera(ctx: &ScriptCtx<'_>, entity: Entity) -> Result<(), Camera3DError> {
    let camera = require_camera(ctx, entity)?;
    if camera.render_type() != CameraRenderType::Base {
        return Err(Camera3DError::NotBaseCamera);
    }
    Ok(())
}

fn require_overlay_camera(ctx: &ScriptCtx<'_>, entity: Entity) -> Result<(), Camera3DError> {
    let camera = require_camera(ctx, entity)?;
    if camera.render_type() != CameraRenderType::Overlay {
        return Err(Camera3DError::NotOverlayCamera);
    }
    Ok(())
}

impl Camera3D {
    /// The main active `Base` 3D camera (highest priority, ties to lower
    /// entity index), or `None` when none is active.
    pub fn main(ctx: &ScriptCtx<'_>) -> Option<Entity> {
        let world = acacia_script_host::engine::world_access(ctx);
        main_camera_3d(world.world()).map(|(entity, _, _)| entity)
    }

    /// Restart this camera's temporal history on every output at its next
    /// render.
    pub fn cut(ctx: &mut ScriptCtx<'_>, entity: Entity) -> Result<(), Camera3DError> {
        require_camera(ctx, entity)?;
        if let Some(mut store) = ctx.resource_mut::<ViewHistoryStore>() {
            store.cut_camera(entity);
        }
        Ok(())
    }

    /// Overlay cameras rendered after this base camera.
    pub fn overlay_stack(ctx: &ScriptCtx<'_>, entity: Entity) -> Result<Vec<Entity>, Camera3DError> {
        require_base_camera(ctx, entity)?;
        Ok(ctx
            .resource::<CameraOverlayStack>()
            .map(|stack| stack.overlays(entity).to_vec())
            .unwrap_or_default())
    }

    /// Append an overlay camera to this base camera's overlay stack.
    pub fn add_overlay(ctx: &mut ScriptCtx<'_>, entity: Entity, overlay: Entity) -> Result<(), Camera3DError> {
        require_base_camera(ctx, entity)?;
        require_overlay_camera(ctx, overlay)?;
        if entity == overlay {
            return Err(Camera3DError::SelfOverlay);
        }
        let mut stack = ctx
            .resource_mut::<CameraOverlayStack>()
            .ok_or(Camera3DError::MissingOverlayStack)?;
        stack.add_overlay(entity, overlay);
        Ok(())
    }

    /// Remove an overlay camera from this base camera's overlay stack.
    pub fn remove_overlay(ctx: &mut ScriptCtx<'_>, entity: Entity, overlay: Entity) -> Result<(), Camera3DError> {
        require_base_camera(ctx, entity)?;
        if let Some(mut stack) = ctx.resource_mut::<CameraOverlayStack>() {
            stack.remove_overlay(entity, overlay);
        }
        Ok(())
    }

    /// Replace this base camera's overlay stack with `overlays`.
    pub fn set_overlay_stack(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        overlays: &[Entity],
    ) -> Result<(), Camera3DError> {
        require_base_camera(ctx, entity)?;
        for &overlay in overlays {
            require_overlay_camera(ctx, overlay)?;
            if entity == overlay {
                return Err(Camera3DError::SelfOverlay);
            }
        }
        if overlays.is_empty() {
            if let Some(mut stack) = ctx.resource_mut::<CameraOverlayStack>() {
                stack.clear(entity);
            }
            return Ok(());
        }
        let mut stack = ctx
            .resource_mut::<CameraOverlayStack>()
            .ok_or(Camera3DError::MissingOverlayStack)?;
        stack.set_overlays(entity, overlays.to_vec());
        Ok(())
    }

    /// Clear all overlay cameras from this base camera's overlay stack.
    pub fn clear_overlay_stack(ctx: &mut ScriptCtx<'_>, entity: Entity) -> Result<(), Camera3DError> {
        require_base_camera(ctx, entity)?;
        if let Some(mut stack) = ctx.resource_mut::<CameraOverlayStack>() {
            stack.clear(entity);
        }
        Ok(())
    }

    /// The EV100 this camera renders at this frame, in its own exposure mode
    /// or the project's default one, with the zones it is in blended in.
    pub fn current_exposure_ev100(ctx: &ScriptCtx<'_>, entity: Entity) -> Result<f32, Camera3DError> {
        let camera = require_camera(ctx, entity)?;
        let world = acacia_script_host::engine::world_access(ctx);
        Ok(camera_3d_exposure(world.world(), entity, &camera).ev100)
    }

    /// Whether none of this camera's last rendered outputs requests further
    /// temporal frames. A camera with no rendered outputs is converged.
    pub fn is_converged(ctx: &ScriptCtx<'_>, entity: Entity) -> Result<bool, Camera3DError> {
        require_camera(ctx, entity)?;
        let _ = ctx.resource::<ViewHistoryStore>();
        let world = acacia_script_host::engine::world_access(ctx);
        Ok(camera_is_converged(world.world(), entity))
    }
}

#[cfg(test)]
#[path = "../tests/camera3d/script_world.rs"]
mod tests;
