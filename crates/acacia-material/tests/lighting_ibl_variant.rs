//! Naga-validate the four preprocessor variants of `shaders/pbr/lighting.wgsl`
//! that `DeferredLightingPipelineRes` compiles:
//!
//!   - baseline (no shadows, no IBL)
//!   - shadows only
//!   - IBL only
//!   - shadows + IBL
//!
//! GPU-free coverage to catch shader regressions in the IBL bindings
//! before the GPU smoke tests in `phase_gate.rs` would.

use std::collections::BTreeSet;

use acacia_material::PbrMaterial;

#[test]
fn lighting_shader_all_four_variants_validate() {
    let cases: &[(&str, &[&str])] = &[
        ("baseline", &[]),
        ("shadows", &["HAS_SHADOWS"]),
        ("ibl", &["HAS_IBL"]),
        ("shadows_ibl", &["HAS_SHADOWS", "HAS_IBL"]),
    ];

    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    );

    for (label, defines) in cases {
        let mut set = BTreeSet::new();
        for d in *defines {
            set.insert((*d).to_string());
        }
        let source = PbrMaterial::lighting_shader_source_with_defines(&set);
        let module = naga::front::wgsl::parse_str(&source)
            .unwrap_or_else(|e| panic!("[{label}] lighting WGSL failed to parse: {e}"));
        validator
            .validate(&module)
            .unwrap_or_else(|e| panic!("[{label}] lighting WGSL failed naga validation: {e:?}"));
    }
}
