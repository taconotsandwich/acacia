//! Registry-driven shader validation: compose and naga-validate every
//! declared variant of every WGSL module acacia-post feeds to the GPU, and
//! pin the precision-prelude entries to the exact strings the runtime
//! produces via `precision::with_precision_prelude`.

use std::collections::BTreeSet;

use acacia_post::precision::{with_precision_prelude, F16_PRELUDE, F32_PRELUDE};
use acacia_post::shader_registry::VARIANT_SETS;
use acacia_shader::{validate_variant_set, ComposedVariant, ShaderVariantSet};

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
    // 11 static modules + scatter (2) + integrate (1) + 6 prelude forms.
    assert_eq!(variants.len(), 20);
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

/// The Rust-side precision-prelude substitution is registered as one static
/// entry per produced form. Each entry must be byte-identical to what
/// `with_precision_prelude` hands to `wgpu` for the same kernel, so the
/// literal prelude copies in the registry cannot drift from
/// `precision::F16_PRELUDE` / `precision::F32_PRELUDE`.
#[test]
fn prelude_entries_match_runtime_composition() {
    let kernels: &[(&str, &str, &str)] = &[
        (
            "bloom_f16",
            "bloom_f32",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/post/bloom.wgsl")),
        ),
        (
            "ssao_f16",
            "ssao_f32",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/post/ssao.wgsl")),
        ),
        (
            "ssr_f16",
            "ssr_f32",
            include_str!(concat!(env!("OUT_DIR"), "/shaders/post/ssr.wgsl")),
        ),
    ];

    for (f16_name, f32_name, kernel) in kernels {
        let f16_entry = find_set(f16_name);
        assert_eq!(
            f16_entry.root_source,
            with_precision_prelude(kernel, true),
            "{f16_name} must match with_precision_prelude(.., true)"
        );
        assert!(f16_entry.root_source.starts_with(F16_PRELUDE));

        let f32_entry = find_set(f32_name);
        assert_eq!(
            f32_entry.root_source,
            with_precision_prelude(kernel, false),
            "{f32_name} must match with_precision_prelude(.., false)"
        );
        assert!(f32_entry.root_source.starts_with(F32_PRELUDE));
    }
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
