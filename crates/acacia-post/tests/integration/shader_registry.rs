//! Registry-driven shader validation: compose and naga-validate every
//! declared variant of every WGSL module acacia-post packages ahead of time.

use std::collections::BTreeSet;

use acacia_post::shader_registry::VARIANT_SETS;
use acacia_shader::{ComposedVariant, ShaderVariantSet, validate_variant_set};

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

fn find_set(name: &str) -> &'static ShaderVariantSet {
    VARIANT_SETS
        .iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("missing registry set '{name}'"))
}

#[test]
fn every_registered_variant_validates() {
    let variants = compose_all();
    // 16 static modules + the composite's output encoding (1) + scatter (2)
    // + integrate (1) + optional-media apply (3) + 6 prelude forms.
    assert_eq!(variants.len(), 29);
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

/// The CLUSTERED_LIGHTS define selects the Forward+ cluster bindings in the
/// volumetric scatter kernel; without it the cluster path must be absent.
#[test]
fn volumetric_scatter_define_selects_clustered_path() {
    let composed = validate_variant_set(find_set("volumetric_scatter")).unwrap();
    let clustered_defines: BTreeSet<String> = ["CLUSTERED_LIGHTS".to_string()].into();

    let plain = composed.iter().find(|v| v.defines.is_empty()).unwrap();
    let clustered = composed
        .iter()
        .find(|v| v.defines == clustered_defines)
        .unwrap();

    assert!(clustered.wgsl.contains("struct ForwardPlusParams"));
    assert!(clustered.wgsl.contains("forward_plus_clusters"));
    assert!(!plain.wgsl.contains("struct ForwardPlusParams"));
    assert!(!plain.wgsl.contains("forward_plus_clusters"));
}
