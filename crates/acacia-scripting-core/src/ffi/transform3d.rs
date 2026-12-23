pub mod local;
pub mod world;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ecs::transform3d::{Transform3D, WorldTransform3D};
use acacia_script_fields::node_guard::DIMENSION_3D;

use crate::error_buffer::set_last_error;
use crate::ffi::transform_shared::TransformOverlayOps;
use crate::script_commands::{self, CoreCommand, PendingTransform3D};
use crate::status::StatusCode;
use crate::types::{FfiQuat, FfiTransform3D, FfiVec3};

struct Transform3dOps;

impl TransformOverlayOps for Transform3dOps {
    type Local = Transform3D;
    type Global = WorldTransform3D;
    type Pending = PendingTransform3D;
    type FfiTransform = FfiTransform3D;

    const MISSING_LOCAL: &'static str = "entity has no Transform3D";
    const MISSING_GLOBAL: &'static str = "entity has no WorldTransform3D";
    const DIMENSION: u8 = DIMENSION_3D;

    fn changed(world: &World, entity: Entity) -> bool {
        acacia_ecs::engine::transform_3d_changed(world, entity)
    }

    fn overlay_or_parent_empty() -> bool {
        script_commands::transform_or_parent_overlay_is_empty()
    }

    fn overlay_get(entity: Entity) -> Option<Self::Pending> {
        script_commands::overlay_get(entity)
    }

    fn apply_pending(local: &mut Transform3D, pending: &PendingTransform3D) {
        if let Some(p) = pending.position {
            local.set_local_position(p);
        }
        if let Some(r) = pending.rotation {
            local.set_local_rotation(r);
        }
        if let Some(s) = pending.scale {
            local.set_local_scale(s);
        }
    }

    fn global_identity() -> WorldTransform3D {
        WorldTransform3D::identity()
    }

    fn combine_global_local(parent: &WorldTransform3D, local: &Transform3D) -> WorldTransform3D {
        parent.combined_with_local(local)
    }

    fn local_identity() -> Transform3D {
        Transform3D::identity()
    }

    fn local_to_ffi(local: Transform3D) -> FfiTransform3D {
        FfiTransform3D::from(local)
    }

    fn global_to_ffi(global: WorldTransform3D) -> FfiTransform3D {
        FfiTransform3D {
            position: FfiVec3::from(global.position()),
            rotation: FfiQuat::from(global.rotation()),
            scale: FfiVec3::from(global.scale()),
        }
    }

    fn local_from_ffi(ffi: FfiTransform3D) -> Transform3D {
        Transform3D::from(ffi)
    }

    fn overlay_record_transform(entity: Entity, ffi: FfiTransform3D) {
        script_commands::overlay_record_transform(entity, ffi);
    }

    fn set_transform_command(entity: Entity, ffi: FfiTransform3D) -> CoreCommand {
        CoreCommand::SetTransform { entity, transform: ffi }
    }
}

#[cfg(test)]
#[path = "../tests/ffi/transform3d/mod.rs"]
mod tests;

pub(crate) fn teleport_status(result: Result<(), acacia_ecs::TransformTeleportError>) -> StatusCode {
    match result {
        Ok(()) => StatusCode::Ok,
        Err(error) => {
            set_last_error(error.message());
            match error {
                acacia_ecs::TransformTeleportError::EntityDead => StatusCode::EntityDead,
                acacia_ecs::TransformTeleportError::RenderSnapshotInUse => StatusCode::NotReady,
            }
        }
    }
}
