use super::*;

#[cfg(test)]
mod tests {
    include!("tests/local_support.rs");
    include!("tests/local_batches.rs");
    include!("tests/local_overlay.rs");
}

include!("tests/dual_path.rs");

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

    include!("tests/world_support.rs");
    include!("tests/world_basic.rs");
    include!("tests/world_hierarchy.rs");
}
