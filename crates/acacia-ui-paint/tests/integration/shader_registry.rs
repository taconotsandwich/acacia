//! Registry-driven shader validation: compose and naga-validate every
//! variant declared in acacia-ui-paint's shader registry through the shared
//! `acacia_shader` harness, with no GPU device required.

use std::collections::BTreeSet;

use acacia_shader::validate_variant_set;
use acacia_ui_paint::shader_registry::VARIANT_SETS;

#[test]
fn every_registered_variant_validates() {
    let mut total = 0;
    for set in VARIANT_SETS {
        let composed =
            validate_variant_set(set).unwrap_or_else(|e| panic!("registry set '{}' failed validation:\n{e}", set.name));
        assert_eq!(composed.len(), set.define_sets.len());
        total += composed.len();
    }
    // Images have 6 variants (plain, PLANAR_YUV, NV12_YUV, each with or without
    // TARGET_NEEDS_SRGB_ENCODE); other color primitives and composites have 2,
    // and clip masks have 1.
    assert_eq!(total, 19);
}

#[test]
fn set_names_are_unique() {
    let names: BTreeSet<&str> = VARIANT_SETS.iter().map(|s| s.name).collect();
    assert_eq!(names.len(), VARIANT_SETS.len());
}
