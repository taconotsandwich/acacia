use acacia_core::Entity;
use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
use acacia_script_fields::node_guard::DIMENSION_3D;

use crate::abi::{In, Out, required};
use crate::error_buffer::{report, set_last_error};
use crate::ffi::transform_shared::{
    TransformOverlayOps, get_batch, patch_local, read_global, read_local, set_batch, write_checked_out, write_transform,
};
use crate::ffi::{access, world_ptr::with_world, world_ptr::with_world_mut};
use crate::script_commands::{self, CoreCommand, PendingTransform3D};
use crate::status::StatusCode;
use crate::types::{FfiEntity, FfiQuat, FfiTransform3D, FfiVec3};

struct Transform3dOps;

impl TransformOverlayOps for Transform3dOps {
    type Local = LocalTransform3D;
    type Global = GlobalTransform3D;
    type Pending = PendingTransform3D;
    type FfiTransform = FfiTransform3D;

    const MISSING_LOCAL: &'static str = "entity has no LocalTransform3D";
    const MISSING_GLOBAL: &'static str = "entity has no GlobalTransform3D";
    const DIMENSION: u8 = DIMENSION_3D;

    fn overlay_or_parent_empty() -> bool {
        script_commands::transform_or_parent_overlay_is_empty()
    }

    fn overlay_get(entity: Entity) -> Option<Self::Pending> {
        script_commands::overlay_get(entity)
    }

    fn apply_pending(local: &mut LocalTransform3D, pending: &PendingTransform3D) {
        if let Some(p) = pending.position {
            local.position = p;
        }
        if let Some(r) = pending.rotation {
            local.rotation = r;
        }
        if let Some(s) = pending.scale {
            local.scale = s;
        }
    }

    fn global_identity() -> GlobalTransform3D {
        GlobalTransform3D::identity()
    }

    fn combine_global_local(parent: &GlobalTransform3D, local: &LocalTransform3D) -> GlobalTransform3D {
        parent.combined_with_local(local)
    }

    fn local_identity() -> LocalTransform3D {
        LocalTransform3D::identity()
    }

    fn local_to_ffi(local: LocalTransform3D) -> FfiTransform3D {
        FfiTransform3D::from(local)
    }

    fn global_to_ffi(global: GlobalTransform3D) -> FfiTransform3D {
        FfiTransform3D {
            position: FfiVec3::from(global.position),
            rotation: FfiQuat::from(global.rotation),
            scale: FfiVec3::from(global.scale),
        }
    }

    fn local_from_ffi(ffi: FfiTransform3D) -> LocalTransform3D {
        LocalTransform3D::from(ffi)
    }

    fn overlay_record_transform(entity: Entity, ffi: FfiTransform3D) {
        script_commands::overlay_record_transform(entity, ffi);
    }

    fn set_transform_command(entity: Entity, ffi: FfiTransform3D) -> CoreCommand {
        CoreCommand::SetTransform { entity, transform: ffi }
    }
}

include!("transform3d/local.rs");
include!("transform3d/global.rs");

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
