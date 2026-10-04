//! Naga-validate the four preprocessor variants of `shaders/pbr/lighting.wgsl`
//! that `DeferredLightingPipelineRes` compiles:
//!
//!   - baseline (no shadows, no IBL)
//!   - shadows only
//!   - IBL only
//!   - shadows + IBL
//!
//! GPU-free coverage to catch shader regressions in the IBL bindings
//! before the GPU smoke tests in `phase_gate.rs` would. The variants are
//! declared by the crate's shader registry and validated through the shared
//! harness.

use std::collections::BTreeSet;

use acacia_material::shader_registry::PBR_DEFERRED_LIGHTING;

#[test]
fn lighting_shader_all_four_variants_validate() {
    let expected: [BTreeSet<&str>; 4] = [
        BTreeSet::new(),
        BTreeSet::from(["HAS_SHADOWS"]),
        BTreeSet::from(["HAS_IBL"]),
        BTreeSet::from(["HAS_IBL", "HAS_SHADOWS"]),
    ];
    let registered: Vec<BTreeSet<&str>> = PBR_DEFERRED_LIGHTING
        .define_sets
        .iter()
        .map(|defines| defines.iter().copied().collect())
        .collect();
    for wanted in &expected {
        assert!(
            registered.contains(wanted),
            "registry must declare the {wanted:?} lighting variant",
        );
    }
    assert_eq!(
        registered.len(),
        expected.len(),
        "registry declares exactly the four pipeline variants",
    );

    acacia_shader::validate_variant_set(&PBR_DEFERRED_LIGHTING).unwrap_or_else(|e| panic!("{e}"));
}
