//! Registry-driven shader validation: compose and naga-validate every
//! declared variant of every WGSL module acacia-light3d feeds to the GPU.

#![cfg(feature = "shader-authoring")]

use std::collections::BTreeSet;

use acacia_light3d::shader_registry::VARIANT_SETS;
use acacia_shader::{ComposedVariant, validate_variant_set};

fn compose_all() -> Vec<ComposedVariant> {
    let mut variants = Vec::new();
    for set in VARIANT_SETS {
        let composed = validate_variant_set(set)
            .unwrap_or_else(|e| panic!("registry set '{}' failed validation:\n{e}", set.name));
        assert_eq!(
            composed.len(),
            set.define_sets.len(),
            "set '{}' must yield one variant per define set",
            set.name
        );
        variants.extend(composed);
    }
    variants
}

#[test]
fn every_registered_variant_validates() {
    let variants = compose_all();
    // The specular filter and BRDF integration, one define-free variant each.
    assert_eq!(variants.len(), 2);
}

#[test]
fn set_names_are_unique() {
    let names: BTreeSet<&str> = VARIANT_SETS.iter().map(|s| s.name).collect();
    assert_eq!(names.len(), VARIANT_SETS.len());
}

#[test]
fn content_keys_are_unique_across_variants() {
    let variants = compose_all();
    let keys: BTreeSet<u64> = variants.iter().map(|v| v.content_key).collect();
    assert_eq!(keys.len(), variants.len());
}
