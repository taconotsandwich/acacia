//! Registry-driven shader validation: compose and naga-validate every
//! declared variant of every WGSL module acacia-render3d feeds to the GPU.

use std::collections::BTreeSet;

use acacia_render3d::shader_registry::VARIANT_SETS;
use acacia_shader::{ComposedVariant, validate_variant_set};

fn defines(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|d| (*d).to_string()).collect()
}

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
    // Six gpu_cull variants plus the fixed skinned deformation shader.
    assert_eq!(variants.len(), 7);
    assert!(
        variants
            .iter()
            .any(|variant| variant.set_name == "skinned_deform")
    );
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

/// The gpu_cull define sets must select the entry point and bindings each
/// runtime call site expects (`cull_shader_source_with` for the single-phase
/// combinations, `two_phase_cull_phase{1,2}_source` for the two-phase ones).
#[test]
fn gpu_cull_define_sets_select_expected_entry_points() {
    let variants = compose_all();
    let cull: Vec<&ComposedVariant> = variants
        .iter()
        .filter(|v| v.set_name == "gpu_cull")
        .collect();
    assert_eq!(cull.len(), 6);

    let find = |names: &[&str]| {
        let want = defines(names);
        cull.iter()
            .find(|v| v.defines == want)
            .unwrap_or_else(|| panic!("missing gpu_cull variant {names:?}"))
    };

    let single = find(&[]);
    assert!(single.wgsl.contains("fn cs_main"));
    assert!(!single.wgsl.contains("fn cs_phase1"));
    assert!(!single.wgsl.contains("fn cs_phase2"));
    // HAS_HIZ off: no pyramid binding, no hiz_cull caller.
    assert!(!single.wgsl.contains("hiz_pyramid"));
    assert!(!single.wgsl.contains("fn hiz_cull"));

    let hiz = find(&["HAS_HIZ"]);
    assert!(hiz.wgsl.contains("fn cs_main"));
    assert!(hiz.wgsl.contains("fn hiz_cull"));
    assert!(
        hiz.wgsl
            .contains("@group(0) @binding(4) var<storage, read> hiz_pyramid")
    );

    let mb = find(&["MULTI_BATCH"]);
    assert!(
        mb.wgsl
            .contains("var<storage, read_write> indirect_args: array<DrawIndexedIndirectArgs>")
    );
    let single_args = "var<storage, read_write> indirect_args: DrawIndexedIndirectArgs;";
    assert!(!mb.wgsl.contains(single_args));
    assert!(single.wgsl.contains(single_args));

    find(&["HAS_HIZ", "MULTI_BATCH"]);

    let phase1 = find(&["HAS_HIZ", "TWO_PHASE"]);
    assert!(phase1.wgsl.contains("fn cs_phase1"));
    assert!(!phase1.wgsl.contains("fn cs_main"));
    assert!(
        phase1
            .wgsl
            .contains("@group(0) @binding(3) var<storage, read_write> rejected_indices")
    );

    let phase2 = find(&["HAS_HIZ", "PHASE2"]);
    assert!(phase2.wgsl.contains("fn cs_phase2"));
    assert!(!phase2.wgsl.contains("fn cs_main"));
    assert!(
        phase2
            .wgsl
            .contains("@group(0) @binding(2) var<storage, read> rejected_indices")
    );
}
