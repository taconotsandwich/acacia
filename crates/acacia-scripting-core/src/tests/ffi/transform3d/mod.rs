use crate::status::StatusCode;
use crate::types::{FfiEntity, FfiQuat, FfiTransform3D, FfiVec3};
use acacia_ffi_abi::Out;

use super::local::{
    acacia_transform3d_get, acacia_transform3d_get_position, acacia_transform3d_get_position_batch,
    acacia_transform3d_set, acacia_transform3d_set_batch, acacia_transform3d_set_position,
    acacia_transform3d_set_position_batch, acacia_transform3d_teleport,
};
use super::world::{
    acacia_transform3d_get_world, acacia_transform3d_get_world_batch, acacia_transform3d_get_world_position,
    acacia_transform3d_get_world_position_batch, acacia_transform3d_get_world_rotation,
    acacia_transform3d_get_world_rotation_batch,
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

    use acacia_core::engine::ToGlam;
    include!("world_support.rs");
    include!("world_basic.rs");
    include!("world_hierarchy.rs");
    include!("world_applied.rs");
}
