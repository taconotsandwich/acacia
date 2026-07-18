//! Registry-driven shader validation for acacia-light2d.
//!
//! `cargo check` does not validate WGSL — the shaders are fed directly to
//! `wgpu::ShaderSource::Wgsl` at runtime, and a malformed shader silently
//! aborts the pass each frame. This composes and naga-validates every
//! variant declared in the crate's shader registry through the shared
//! `acacia_shader` harness, with no GPU device required.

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
    // light2d + shadow2d, one static variant each.
    assert_eq!(total, 2);
}

#[test]
fn set_names_are_unique() {
    let names: BTreeSet<&str> = VARIANT_SETS.iter().map(|s| s.name).collect();
    assert_eq!(names.len(), VARIANT_SETS.len());
}
