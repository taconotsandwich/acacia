//! Registry-driven shader validation: compose and naga-validate every
//! declared variant of every WGSL module acacia-render feeds to the GPU.

use std::collections::BTreeSet;

use acacia_render::shader_registry::VARIANT_SETS;
use acacia_shader::{ComposedVariant, validate_variant_set};

fn compose_all() -> Vec<ComposedVariant> {
    let mut variants = Vec::new();
    for set in VARIANT_SETS {
        let composed =
            validate_variant_set(set).unwrap_or_else(|e| panic!("registry set '{}' failed validation:\n{e}", set.name));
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
    // The debug immediate module, depth resolve in its three forms and the
    // packed colour resolve of each deferred carrier.
    // 1 immediate + 4 depth_resolve + 3 packed_color_resolve + 3 shared filters = 11.
    assert_eq!(variants.len(), 11);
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
