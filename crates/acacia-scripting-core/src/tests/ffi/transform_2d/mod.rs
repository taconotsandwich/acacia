use crate::abi::Out;
use crate::status::StatusCode;
use crate::types::{FfiEntity, FfiTransform2D, FfiVec2};

use super::global::{
    acacia_entity_get_global_position_2d, acacia_entity_get_global_position_2d_batch,
    acacia_entity_get_global_rotation_2d, acacia_entity_get_global_rotation_2d_batch,
    acacia_entity_get_global_transform_2d, acacia_entity_get_global_transform_2d_batch,
};
use super::local::{
    acacia_entity_get_position_2d, acacia_entity_get_position_2d_batch, acacia_entity_get_rotation_2d,
    acacia_entity_get_rotation_2d_batch, acacia_entity_get_transform_2d, acacia_entity_set_position_2d,
    acacia_entity_set_position_2d_batch, acacia_entity_set_rotation_2d, acacia_entity_set_rotation_2d_batch,
    acacia_entity_set_transform_2d, acacia_entity_set_transform_2d_batch,
};

include!("local_support.rs");
include!("local_batches.rs");
include!("local_overlay.rs");
include!("dimensions.rs");

include!("world_space.rs");
include!("transformless_parent.rs");
