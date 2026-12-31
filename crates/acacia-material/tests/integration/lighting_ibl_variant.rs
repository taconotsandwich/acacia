//! Naga-validate the preprocessor variants of `shaders/pbr/lighting.wgsl`
//! that `DeferredLightingPipelineRes` compiles:
//!
//!   - unshadowed (lights and image-based lighting)
//!   - shadowed (lights, shadows and image-based lighting)
//!
//! Each lighting variant also supports separate diffuse and sharp outputs.
//!
//! GPU-free coverage to catch shader regressions in the lighting group
//! before the GPU smoke tests in `phase_gate.rs` would. The variants are
//! declared by the crate's shader registry and validated through the shared
//! harness.

use std::collections::BTreeSet;

use acacia_material::shader_registry::PBR_DEFERRED_LIGHTING;

#[test]
fn lighting_shader_variants_validate() {
    let expected = [
        BTreeSet::new(),
        BTreeSet::from(["HAS_SHADOWS"]),
        BTreeSet::from(["HAS_SSS_SPLIT"]),
        BTreeSet::from(["HAS_SHADOWS", "HAS_SSS_SPLIT"]),
        BTreeSet::from(["HAS_SSR"]),
        BTreeSet::from(["HAS_SSR", "HAS_SHADOWS"]),
        BTreeSet::from(["HAS_SSR", "HAS_SSS_SPLIT"]),
        BTreeSet::from(["HAS_SSR", "HAS_SHADOWS", "HAS_SSS_SPLIT"]),
        BTreeSet::from(["HAS_COOKIES"]),
        BTreeSet::from(["HAS_COOKIES", "HAS_SHADOWS"]),
        BTreeSet::from(["HAS_COOKIES", "HAS_SSS_SPLIT"]),
        BTreeSet::from(["HAS_COOKIES", "HAS_SHADOWS", "HAS_SSS_SPLIT"]),
        BTreeSet::from(["HAS_COOKIES", "HAS_SSR"]),
        BTreeSet::from(["HAS_COOKIES", "HAS_SSR", "HAS_SHADOWS"]),
        BTreeSet::from(["HAS_COOKIES", "HAS_SSR", "HAS_SSS_SPLIT"]),
        BTreeSet::from(["HAS_COOKIES", "HAS_SSR", "HAS_SHADOWS", "HAS_SSS_SPLIT"]),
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
        "registry declares every compiled pipeline variant",
    );

    acacia_shader::validate_variant_set(&PBR_DEFERRED_LIGHTING).unwrap_or_else(|e| panic!("{e}"));
}
