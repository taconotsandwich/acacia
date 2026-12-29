use crate::status::StatusCode;
use crate::types::{FfiEntity, FfiTransform2D, FfiVec2};
use acacia_ffi_abi::Out;

use super::local::{
    acacia_transform2d_get, acacia_transform2d_get_position, acacia_transform2d_get_position_batch,
    acacia_transform2d_get_rotation, acacia_transform2d_get_rotation_batch, acacia_transform2d_set,
    acacia_transform2d_set_batch, acacia_transform2d_set_position, acacia_transform2d_set_position_batch,
    acacia_transform2d_set_rotation, acacia_transform2d_set_rotation_batch, acacia_transform2d_teleport,
};
use super::world::{
    acacia_transform2d_get_world, acacia_transform2d_get_world_batch, acacia_transform2d_get_world_position,
    acacia_transform2d_get_world_position_batch, acacia_transform2d_get_world_rotation,
    acacia_transform2d_get_world_rotation_batch,
};

include!("local_support.rs");
include!("local_batches.rs");
include!("local_overlay.rs");
include!("dimensions.rs");
include!("teleport.rs");

include!("world_space.rs");
include!("transformless_parent.rs");
