use crate::abi::Out;
use crate::types::{FfiEntity, FfiQuat, FfiTransform3D, FfiVec3};

use super::global::{
    acacia_entity_get_global_position_3d, acacia_entity_get_global_position_3d_batch,
    acacia_entity_get_global_rotation_3d, acacia_entity_get_global_rotation_3d_batch,
    acacia_entity_get_global_transform_3d, acacia_entity_get_global_transform_3d_batch,
};
use super::local::{
    acacia_entity_get_position_3d, acacia_entity_get_position_3d_batch, acacia_entity_get_transform_3d,
    acacia_entity_set_position_3d, acacia_entity_set_position_3d_batch, acacia_entity_set_transform_3d,
    acacia_entity_set_transform_3d_batch, acacia_entity_teleport_transform_3d,
};

include!("local_support.rs");
include!("local_batches.rs");
include!("local_overlay.rs");

include!("dual_path.rs");
include!("teleport.rs");

#[cfg(test)]
mod world_space_read_your_writes_tests {
    //! Read-your-writes for the WORLD-space transform getters. The local getters
    //! already merge the per-field overlay (see the `tests` module above); these
    //! tests guard that a script's write to a world-space property is visible to
    //! a same-frame read of that property (and of derived reads like Forward) on
    //! the entity itself AND through the full ancestor chain: a same-frame write
    //! to any ANCESTOR (transform field or pending reparent) is reflected in a
    //! child's world read, recomputed via the same affine composition propagation
    //! uses. The centerpiece is `flush_equivalence_golden_matches_propagation`,
    //! which asserts same-frame overlaid reads equal the post-flush propagated
    //! globals bit-for-bit.

    include!("world_support.rs");
    include!("world_basic.rs");
    include!("world_hierarchy.rs");
}
