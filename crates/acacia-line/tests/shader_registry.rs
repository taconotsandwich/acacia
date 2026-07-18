//! Registry-driven shader validation: compose and naga-validate the line
//! ribbon shader declared in acacia-line's registry through the shared
//! `acacia_shader` harness, with no GPU device required.

use acacia_line::shader_registry::VARIANT_SETS;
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
    // The single inline line/trail ribbon module.
    assert_eq!(total, 1);
}
