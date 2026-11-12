use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};

use crate::abi::{ArgError, In, Out, out_slice, query_out_slice, required, slice};
use crate::error_buffer::{report, set_last_error};
use crate::ffi::batch::{each_status, write_result};
use crate::ffi::{
    access,
    world_ptr::{with_world, with_world_mut},
};
use crate::status::StatusCode;
use crate::types::{FfiEntity, FfiQuat, FfiTransform3D, FfiVec3};

#[path = "transform3d/read_through.rs"]
mod read_through;
use read_through::overlaid_global_transform_3d;

include!("transform3d/local.rs");
include!("transform3d/global.rs");

#[cfg(test)]
#[path = "../tests/ffi/transform3d/mod.rs"]
mod tests;

pub(crate) fn teleport_status(
    result: Result<(), acacia_ecs::TransformTeleportError>,
) -> StatusCode {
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
