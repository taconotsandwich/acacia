//! Registry-driven shader validation for acacia-light2d.
//!
//! `cargo check` does not validate WGSL. This composes and naga-validates every
//! variant declared in the crate's build-time registry through the shared
//! `acacia_shader` harness, with no GPU device required; the shipping runtime
//! consumes only the resulting baked packages.

use std::collections::BTreeSet;

use acacia_light2d::shader_registry::VARIANT_SETS;
use acacia_shader::validate_variant_set;

#[test]
fn every_registered_variant_validates() {
    let mut total = 0;
    for set in VARIANT_SETS {
        let composed = validate_variant_set(set)
            .unwrap_or_else(|e| panic!("registry set '{}' failed validation:\n{e}", set.name));
        assert_eq!(composed.len(), set.define_sets.len());
        total += composed.len();
    }
    // light2d for linear and encoded outputs, plus shadow2d.
    assert_eq!(total, 3);
}

#[test]
fn set_names_are_unique() {
    let names: BTreeSet<&str> = VARIANT_SETS.iter().map(|s| s.name).collect();
    assert_eq!(names.len(), VARIANT_SETS.len());
}
