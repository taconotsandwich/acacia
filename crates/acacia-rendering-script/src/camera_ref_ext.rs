//! Sealed script extension on [`acacia_render::CameraRef`] for constructing a
//! checked camera reference against the live world via [`ScriptCtx`].

use acacia_core::Entity;
use acacia_render::CameraRef;
use acacia_script_host::ctx::ScriptCtx;

/// Script-facing checked constructor on [`CameraRef`].
///
/// Sealed so game code cannot implement it.
pub trait CameraRefScriptExt: crate::engine::Sealed {
    /// Return a [`CameraRef`] naming `entity` when `entity` is alive and
    /// carries a 2D or 3D camera component, or `None` otherwise.
    fn from_entity(ctx: &ScriptCtx<'_>, entity: Entity) -> Option<CameraRef>;
}

impl CameraRefScriptExt for CameraRef {
    fn from_entity(ctx: &ScriptCtx<'_>, entity: Entity) -> Option<CameraRef> {
        let world = acacia_script_host::engine::world_access(ctx);
        (world.is_alive(entity) && acacia_render::is_camera_target(world.world(), entity))
            .then(|| acacia_render::engine::camera_ref_from_entity_unchecked(entity))
    }
}

#[cfg(test)]
#[path = "tests/camera_ref_ext.rs"]
mod tests;
