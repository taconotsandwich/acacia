use super::c_abi::{DescriptorSymbol, check_symbols, parse_descriptor_symbols};
use super::deprecated;
use super::dimension_names::{check_crate_name_list, check_module_names_in_source, has_separated_dimension};
use super::rust_public_api::parse_public_api_output;

#[test]
fn c_abi_accepts_valid_domain_operation_symbols() {
    let symbols = vec![
        DescriptorSymbol {
            file: "crates/acacia-physics2d-ffi/api/physics2d.toml".to_owned(),
            name: "acacia_physics2d_raycast".to_owned(),
        },
        DescriptorSymbol {
            file: "crates/acacia-physics3d-ffi/api/physics3d.toml".to_owned(),
            name: "acacia_physics3d_raycast".to_owned(),
        },
        DescriptorSymbol {
            file: "crates/acacia-bindgen/api/error.toml".to_owned(),
            name: "acacia_error_get_last".to_owned(),
        },
        DescriptorSymbol {
            file: "crates/acacia-particles2d-ffi/api/particle_system2d.toml".to_owned(),
            name: "acacia_particle_system2d_emit".to_owned(),
        },
    ];
    let violations = check_symbols(&symbols);
    assert!(violations.is_empty(), "expected no violations, got {violations:?}");
}

#[test]
fn c_abi_flags_separator_before_dimension() {
    let symbols = vec![DescriptorSymbol {
        file: "crates/acacia-physics2d-ffi/api/physics_2d.toml".to_owned(),
        name: "acacia_physics_2d_raycast".to_owned(),
    }];
    let violations = check_symbols(&symbols);
    assert_eq!(violations.len(), 1);
    assert!(violations[0].message.contains("without a `_` separator"));
}

#[test]
fn c_abi_flags_dimension_on_operation_and_operation_before_domain() {
    let symbols = vec![
        DescriptorSymbol {
            file: "crates/acacia-audio-ffi/api/audio.toml".to_owned(),
            name: "acacia_audio_voice_set_position2d".to_owned(),
        },
        DescriptorSymbol {
            file: "crates/acacia-bindgen/api/error.toml".to_owned(),
            name: "acacia_get_last_error".to_owned(),
        },
    ];
    let violations = check_symbols(&symbols);
    assert_eq!(violations.len(), 2, "{violations:?}");
    assert!(
        violations
            .iter()
            .any(|v| v.subject == "acacia_audio_voice_set_position2d")
    );
    assert!(violations.iter().any(|v| v.subject == "acacia_get_last_error"));
}

#[test]
fn c_abi_flags_missing_dimension_twin() {
    let symbols = vec![
        DescriptorSymbol {
            file: "crates/acacia-terrain2d-ffi/api/terrain2d.toml".to_owned(),
            name: "acacia_terrain2d_sample".to_owned(),
        },
        DescriptorSymbol {
            file: "crates/acacia-terrain3d-ffi/api/terrain.toml".to_owned(),
            name: "acacia_terrain_sample".to_owned(),
        },
    ];
    let violations = check_symbols(&symbols);
    assert_eq!(violations.len(), 1, "{violations:?}");
    assert_eq!(violations[0].subject, "acacia_terrain_sample");
}

#[test]
fn c_abi_parses_functions_from_descriptor_toml() {
    let toml = r#"
[[functions]]
name = "acacia_transform3d_get"
returns = "StatusCode"

[[functions]]
name = "acacia_transform3d_set"
returns = "StatusCode"
"#;
    let symbols = parse_descriptor_symbols("test.toml", toml).expect("valid toml");
    assert_eq!(symbols.len(), 2);
    assert_eq!(symbols[0].name, "acacia_transform3d_get");
    assert_eq!(symbols[1].name, "acacia_transform3d_set");
}

#[test]
fn dimension_names_accepts_attached_and_flags_separated() {
    assert!(!has_separated_dimension("transform2d"));
    assert!(!has_separated_dimension("acacia-navigation3d"));
    assert!(!has_separated_dimension("acacia-physics2d-ffi"));
    assert!(has_separated_dimension("transform_2d"));
    assert!(has_separated_dimension("view_3d"));
    assert!(has_separated_dimension("acacia-physics-2d"));
    assert!(has_separated_dimension("transform2D"));

    let crate_violations = check_crate_name_list(&["acacia-physics2d".to_owned(), "acacia-physics-3d".to_owned()]);
    assert_eq!(crate_violations.len(), 1);
    assert_eq!(crate_violations[0].subject, "acacia-physics-3d");

    let mod_violations =
        check_module_names_in_source("src/lib.rs", "pub mod transform2d; pub mod transform_2d; mod view_3d;");
    assert_eq!(mod_violations.len(), 2, "{mod_violations:?}");
    assert_eq!(mod_violations[0].subject, "mod transform_2d");
    assert_eq!(mod_violations[1].subject, "mod view_3d");
}

#[test]
fn deprecated_flags_attribute_and_allows_allow_deprecated() {
    let good = r#"
#[allow(deprecated)]
pub fn call_apple_api() {}
"#;
    assert!(deprecated::check_source("good.rs", good).is_empty());

    let bad = r#"
#[deprecated(note = "use new_name")]
pub fn old_name() {}

#[core::deprecated]
pub struct OldStruct;
"#;
    let violations = deprecated::check_source("bad.rs", bad);
    assert_eq!(violations.len(), 2, "{violations:?}");
}

#[test]
fn public_api_parser_extracts_types_members_data_enums_and_skips_trait_impls() {
    let sample = r#"
pub mod acacia_curve
pub mod acacia_curve::ease
pub enum acacia_curve::ease::Ease
pub acacia_curve::ease::Ease::Back
pub acacia_curve::ease::Ease::Back::overshoot: f32
pub acacia_curve::ease::Ease::Linear
impl acacia_curve::ease::Ease
pub fn acacia_curve::ease::Ease::evaluate(self, f32) -> f32
impl core::fmt::Debug for acacia_curve::ease::Ease
pub fn acacia_curve::ease::Ease::fmt(&self, &mut core::fmt::Formatter<'_>) -> core::fmt::Result
pub struct acacia_curve::ease::FfiEase
pub struct acacia_curve::ease::CurveKey<T>
pub acacia_curve::ease::CurveKey::time: f32
pub const acacia_curve::ease::Ease::SMOOTH_STEP: Self
pub const acacia_curve::curve::MAX_CURVE_KEYS: usize
pub static acacia_curve::GLOBAL_LIMIT: usize
pub enum acacia_gizmos::GizmoDepthMode
pub acacia_gizmos::GizmoDepthMode::Normal
pub acacia_gizmos::GizmoDepthMode::Occluded(f32)
pub fn acacia_curve::sample_linear_pairs(&[(f32, f32)], f32) -> f32
"#;
    let entries = parse_public_api_output("acacia-curve", "Acacia.Engine", sample);
    assert!(entries.iter().any(|e| e.kind == "data_enum" && e.type_name == "Ease"));
    assert!(
        entries
            .iter()
            .any(|e| e.kind == "data_enum" && e.type_name == "GizmoDepthMode")
    );
    assert!(entries.iter().any(|e| {
        e.kind == "variant" && e.type_name == "GizmoDepthMode" && e.member_name == "Occluded" && e.detail == "data"
    }));
    assert!(
        entries
            .iter()
            .any(|e| e.kind == "variant" && e.type_name == "Ease" && e.member_name == "Back" && e.detail == "data")
    );
    assert!(
        entries
            .iter()
            .any(|e| e.kind == "variant" && e.type_name == "Ease" && e.member_name == "Linear" && e.detail == "unit")
    );
    assert!(
        entries
            .iter()
            .any(|e| e.kind == "method" && e.type_name == "Ease" && e.member_name == "evaluate")
    );
    assert!(
        entries
            .iter()
            .any(|e| e.kind == "field" && e.type_name == "CurveKey" && e.member_name == "time")
    );
    assert!(
        entries
            .iter()
            .any(|e| e.kind == "const" && e.type_name == "Ease" && e.member_name == "SMOOTH_STEP")
    );
    assert!(
        entries
            .iter()
            .any(|e| e.kind == "const" && e.type_name.is_empty() && e.member_name == "MAX_CURVE_KEYS")
    );
    assert!(
        entries
            .iter()
            .any(|e| e.kind == "static" && e.type_name.is_empty() && e.member_name == "GLOBAL_LIMIT")
    );
    assert!(
        entries
            .iter()
            .any(|e| e.kind == "fn" && e.type_name.is_empty() && e.member_name == "sample_linear_pairs")
    );
    assert!(!entries.iter().any(|e| e.member_name == "fmt"));
    assert!(!entries.iter().any(|e| e.type_name == "FfiEase"));
}
