use std::collections::{BTreeMap, BTreeSet};

use super::c_abi::{DescriptorSymbol, check_symbols, parse_descriptor_symbols};
use super::deprecated;
use super::derive_attributes::{
    DeriveAttributeCatalog, extract_attributes_from_source, extract_pub_structs_from_source,
};
use super::dimension_names::{check_crate_name_list, check_module_names_in_source, has_separated_dimension};
use super::rust_public_api::{
    parse_public_api_output, parse_public_api_output_with_structs, parse_script_api_output_with_structs,
};
use super::script_crates::target_assembly_for_crate;
use super::script_module::{inspect_crate_script_module, inspect_script_module_source};
use super::script_seed::{SeedRow, parse_seed_diagnostics};
use super::type_alias::{expand_type_aliases_with_provider, parse_alias_target};
use super::vague_error_variant;

mod facade_modules;
mod public_api_parser;
mod script_surface_audit;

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

#[test]
fn vague_error_variant_flags_error_enums_and_allows_non_errors() {
    let source = r#"
pub enum NonErrorKind {
    Other,
    Failed,
    Source,
}

pub enum AssetLoadError {
    MissingManifest,
    Other(String),
    Load(String),
}

pub enum CustomFault {
    Timeout,
    CommandFailed,
}

impl std::error::Error for CustomFault {}

#[derive(thiserror::Error, Debug)]
pub enum DerivedFailure {
    #[error("bad")]
    Refused,
    #[error("ok")]
    InvalidHeader,
}
"#;
    let violations = vague_error_variant::check_source("src/errors.rs", source);
    let subjects: Vec<&str> = violations.iter().map(|v| v.subject.as_str()).collect();
    assert_eq!(
        subjects,
        vec![
            "AssetLoadError::Other",
            "AssetLoadError::Load",
            "CustomFault::CommandFailed",
            "DerivedFailure::Refused",
        ]
    );
}

#[test]
fn derive_attributes_and_pub_struct_order_extract_cleanly() {
    let proc_src = r#"
#[proc_macro_attribute]
pub fn script(attr: TokenStream, item: TokenStream) -> TokenStream { item }

#[proc_macro_derive(Component, attributes(component, entities))]
pub fn derive_component(input: TokenStream) -> TokenStream { input }

editor_hook!(
    /// Hook doc
    on_code_loaded,
    "codeLoaded"
);
"#;
    let attrs = extract_attributes_from_source(proc_src);
    assert!(attrs.contains(&("script".to_owned(), "proc_macro_attribute".to_owned())));
    assert!(attrs.contains(&("component".to_owned(), "derive_helper".to_owned())));
    assert!(attrs.contains(&("entities".to_owned(), "derive_helper".to_owned())));
    assert!(attrs.contains(&("on_code_loaded".to_owned(), "proc_macro_attribute".to_owned())));

    let struct_src = r#"
pub struct ContactPoint3D {
    pub point: Vec3,
    pub normal: Vec3,
    pub depth: f32,
}
pub struct PrivateFieldStruct {
    pub a: i32,
    b: i32,
}
"#;
    let structs = extract_pub_structs_from_source(struct_src);
    assert_eq!(
        structs.get("ContactPoint3D").map(Vec::as_slice),
        Some(&["point".to_owned(), "normal".to_owned(), "depth".to_owned()][..])
    );
    assert!(!structs.contains_key("PrivateFieldStruct"));

    let api_sample = r#"
pub struct acacia_physics3d::ContactPoint3D
impl acacia_physics3d::ContactPoint3D
pub fn acacia_physics3d::ContactPoint3D::from_name(&str) -> core::option::Option<Self>
pub trait acacia_physics3d::Update
pub fn acacia_physics3d::Update::update(&mut self)
pub fn acacia_physics3d::raycast(f32) -> core::result::Result<bool, ()>
pub const acacia_physics3d::MAX_HITS: usize
"#;
    let entries = parse_public_api_output_with_structs("acacia-physics3d", "Acacia.Engine", api_sample, &structs);
    assert!(entries.iter().any(|e| {
        e.kind == "struct" && e.type_name == "ContactPoint3D" && e.detail == "pub_fields=point,normal,depth"
    }));
    assert!(entries.iter().any(|e| {
        e.kind == "method"
            && e.type_name == "ContactPoint3D"
            && e.member_name == "from_name"
            && e.detail == "assoc|fallible"
    }));
    assert!(entries.iter().any(|e| {
        e.kind == "method" && e.type_name == "Update" && e.member_name == "update" && e.detail == "trait"
    }));
    assert!(
        entries
            .iter()
            .any(|e| { e.kind == "fn" && e.member_name == "raycast" && e.detail == "mods=physics3d|fallible" })
    );
    assert!(
        entries
            .iter()
            .any(|e| { e.kind == "const" && e.member_name == "MAX_HITS" && e.detail == "mods=physics3d" })
    );
}

#[test]
fn script_module_discovery_enforces_no_globs_and_collects_explicit_exports() {
    let valid_src = r#"
pub struct RaycastHit2D;
pub fn raycast() {}

pub mod script {
    pub use crate::{RaycastHit2D, raycast};
    pub use crate::internal::OldName as NewName;
}
"#;
    let exports = inspect_script_module_source("acacia-physics2d", valid_src)
        .expect("valid script module parses")
        .expect("script module is present");
    assert!(exports.contains("RaycastHit2D"));
    assert!(exports.contains("raycast"));
    assert!(exports.contains("NewName"));

    let private_mod_src = r#"
mod script {
    pub use crate::RaycastHit2D;
}
"#;
    assert_eq!(
        inspect_script_module_source("acacia-physics2d", private_mod_src).expect("private mod parses"),
        None
    );

    let glob_src = r#"
pub mod script {
    pub use crate::*;
}
"#;
    let err = inspect_script_module_source("acacia-physics2d", glob_src).unwrap_err();
    assert!(err.contains("glob"), "expected glob error, got: {err}");
}

#[test]
fn script_module_records_the_crate_that_defines_each_foreign_export() {
    let root = tempfile::tempdir().expect("temp workspace");
    let src = root.path().join("crates/acacia-thin/src");
    std::fs::create_dir_all(&src).expect("crate dir");
    std::fs::write(src.join("lib.rs"), "pub mod script;\n").expect("lib.rs");
    std::fs::write(
        src.join("script.rs"),
        "pub use acacia_runtime_core::{Ctx, ctx::Handle as Renamed};\n\
         pub use crate::Local;\n\
         pub use acacia_thin::SelfNamed;\n",
    )
    .expect("script.rs");

    let info = inspect_crate_script_module(root.path(), "acacia-thin", "acacia-thin")
        .expect("module parses")
        .expect("module found");

    let foreign: Vec<(&str, &str)> = info
        .foreign_sources
        .iter()
        .map(|(name, source)| (name.as_str(), source.as_str()))
        .collect();
    assert_eq!(
        foreign,
        [("Ctx", "acacia-runtime-core"), ("Renamed", "acacia-runtime-core")]
    );
}

#[test]
fn script_api_parser_includes_exported_types_members_and_attributes_only() {
    let api_sample = r#"
pub mod acacia_physics2d::script
pub struct acacia_physics2d::ExportedHit
pub struct acacia_physics2d::script::ExportedHit
pub acacia_physics2d::ExportedHit::distance: f32
impl acacia_physics2d::ExportedHit
pub fn acacia_physics2d::ExportedHit::is_valid(&self) -> bool
pub struct acacia_physics2d::InternalPlugin
impl acacia_physics2d::InternalPlugin
pub fn acacia_physics2d::InternalPlugin::build(&self)
pub fn acacia_physics2d::raycast(f32) -> core::option::Option<bool>
pub fn acacia_physics2d::script::raycast(f32) -> core::option::Option<bool>
pub fn acacia_physics2d::internal_system()
pub const acacia_physics2d::MAX_HITS: usize
pub const acacia_physics2d::script::MAX_HITS: usize
pub const acacia_physics2d::INTERNAL_LIMIT: usize
pub use acacia_physics2d::script::script
"#;
    let mut attr_catalog = DeriveAttributeCatalog::default();
    attr_catalog
        .proc_macro_attrs
        .insert("script".to_owned(), "Acacia.Engine".to_owned());
    let script_exports = BTreeSet::from(["ExportedHit".to_owned(), "raycast".to_owned(), "MAX_HITS".to_owned()]);

    let entries = parse_script_api_output_with_structs(
        "acacia-physics2d",
        target_assembly_for_crate("acacia-physics2d"),
        api_sample,
        &BTreeMap::new(),
        &script_exports,
        &attr_catalog,
    );

    assert!(entries.iter().all(|e| e.is_script_api));
    assert!(
        entries
            .iter()
            .any(|e| e.kind == "struct" && e.type_name == "ExportedHit")
    );
    assert!(
        entries
            .iter()
            .any(|e| e.kind == "field" && e.type_name == "ExportedHit" && e.member_name == "distance")
    );
    assert!(
        entries
            .iter()
            .any(|e| e.kind == "method" && e.type_name == "ExportedHit" && e.member_name == "is_valid")
    );
    assert!(
        entries
            .iter()
            .any(|e| { e.kind == "fn" && e.member_name == "raycast" && e.detail == "mods=physics2d|fallible" })
    );
    assert!(
        entries
            .iter()
            .any(|e| { e.kind == "const" && e.member_name == "MAX_HITS" && e.detail == "mods=physics2d" })
    );
    assert!(
        entries
            .iter()
            .any(|e| e.kind == "attribute" && e.member_name == "script")
    );

    assert!(!entries.iter().any(|e| e.type_name == "InternalPlugin"));
    assert!(!entries.iter().any(|e| e.member_name == "internal_system"));
    assert!(!entries.iter().any(|e| e.member_name == "INTERNAL_LIMIT"));

    assert_eq!(target_assembly_for_crate("acacia-editor-host"), "Acacia.Editor");
    assert_eq!(target_assembly_for_crate("acacia-test"), "Acacia.Testing");
    assert_eq!(target_assembly_for_crate("acacia-physics2d"), "Acacia.Engine");
}

#[test]
fn script_seed_parses_acaapi009_diagnostics() {
    let sample = concat!(
        "CSC : warning ACAAPI009: acacia-physics2d\tAcacia.Engine\tstruct\t",
        "ContactPoint2D\tContactPoint2D [/repo/Acacia.Engine.csproj]\n",
        "CSC : warning ACAAPI009: acacia-physics2d\tAcacia.Engine\tfn\t",
        "raycast\tPhysics2D.TryRaycast [/repo/Acacia.Engine.csproj]\n",
        "CSC : warning ACAAPI009: acacia-physics2d\tAcacia.Engine\tstruct\t",
        "ContactPoint2D\tContactPoint2D [/repo/Acacia.Engine.csproj]\n",
    );
    let rows = parse_seed_diagnostics(sample);
    assert_eq!(
        rows,
        vec![
            SeedRow {
                crate_name: "acacia-physics2d".to_owned(),
                target_assembly: "Acacia.Engine".to_owned(),
                rust_kind: "fn".to_owned(),
                rust_name: "raycast".to_owned(),
                cs_twin: "Physics2D.TryRaycast".to_owned(),
            },
            SeedRow {
                crate_name: "acacia-physics2d".to_owned(),
                target_assembly: "Acacia.Engine".to_owned(),
                rust_kind: "struct".to_owned(),
                rust_name: "ContactPoint2D".to_owned(),
                cs_twin: "ContactPoint2D".to_owned(),
            },
        ]
    );
}

#[test]
fn reexported_proc_macros_resolve_through_host_crates_script_modules() {
    let root = acacia_dev_support::workspace_root().expect("workspace root");
    let catalog = super::derive_attributes::collect_attribute_catalog(&root).expect("attribute catalog");

    // 1. acacia-script-rs re-exporting engine AND editor attributes from acacia-script-rs-derive.
    let script_rs_exports = BTreeSet::from([
        "script".to_owned(),
        "options".to_owned(),
        "project_settings".to_owned(),
        "menu_item".to_owned(),
        "on_code_loaded".to_owned(),
    ]);
    let script_rs_entries = parse_script_api_output_with_structs(
        "acacia-script-rs",
        target_assembly_for_crate("acacia-script-rs"),
        "",
        &BTreeMap::new(),
        &script_rs_exports,
        &catalog,
    );
    assert!(
        script_rs_entries
            .iter()
            .any(|e| e.kind == "attribute" && e.member_name == "script" && e.target_assembly == "Acacia.Engine")
    );
    assert!(
        script_rs_entries
            .iter()
            .any(|e| e.kind == "attribute" && e.member_name == "options" && e.target_assembly == "Acacia.Engine")
    );
    assert!(script_rs_entries.iter().any(|e| {
        e.kind == "attribute" && e.member_name == "project_settings" && e.target_assembly == "Acacia.Engine"
    }));
    assert!(
        script_rs_entries
            .iter()
            .any(|e| e.kind == "attribute" && e.member_name == "replicated" && e.target_assembly == "Acacia.Engine"),
        "`#[script]` brings the field attribute it reads"
    );
    let workspace = super::derive_attributes::collect_workspace_attributes(&root).expect("workspace attributes");
    assert!(
        workspace.iter().any(|e| {
            e.crate_name == "acacia-script-rs-derive"
                && e.member_name == "replicated"
                && e.target_assembly == "Acacia.Engine"
        }),
        "the seed lists the field attribute `#[script]` reads"
    );
    assert!(
        script_rs_entries
            .iter()
            .any(|e| e.kind == "attribute" && e.member_name == "menu_item" && e.target_assembly == "Acacia.Editor")
    );
    assert!(script_rs_entries.iter().any(|e| {
        e.kind == "attribute" && e.member_name == "on_code_loaded" && e.target_assembly == "Acacia.Editor"
    }));

    // 2. acacia-net re-exporting acacia-net-derive derive macros and attribute macro.
    let net_exports = BTreeSet::from([
        "NetMessage".to_owned(),
        "client_rpc".to_owned(),
        "server_rpc".to_owned(),
        "network_methods".to_owned(),
    ]);
    let net_entries = parse_script_api_output_with_structs(
        "acacia-net",
        target_assembly_for_crate("acacia-net"),
        "",
        &BTreeMap::new(),
        &net_exports,
        &catalog,
    );
    for expected in ["net_message", "client_rpc", "server_rpc", "network_methods"] {
        assert!(
            net_entries
                .iter()
                .any(|e| e.kind == "attribute" && e.member_name == expected && e.target_assembly == "Acacia.Engine"),
            "missing re-exported attribute `{expected}` on acacia-net"
        );
    }

    // 3. acacia-zone re-exporting ZoneOverride from acacia-derive.
    let zone_exports = BTreeSet::from(["ZoneOverride".to_owned()]);
    let zone_entries = parse_script_api_output_with_structs(
        "acacia-zone",
        target_assembly_for_crate("acacia-zone"),
        "",
        &BTreeMap::new(),
        &zone_exports,
        &catalog,
    );
    for expected in ["zone_override", "zone_field"] {
        assert!(
            zone_entries
                .iter()
                .any(|e| e.kind == "attribute" && e.member_name == expected && e.target_assembly == "Acacia.Engine"),
            "missing re-exported attribute `{expected}` on acacia-zone"
        );
    }

    // 4. acacia-test re-exporting acacia-test-derive attribute macros.
    let test_exports = BTreeSet::from([
        "acacia_test".to_owned(),
        "before_each".to_owned(),
        "after_each".to_owned(),
    ]);
    let test_entries = parse_script_api_output_with_structs(
        "acacia-test",
        target_assembly_for_crate("acacia-test"),
        "",
        &BTreeMap::new(),
        &test_exports,
        &catalog,
    );
    for expected in ["acacia_test", "before_each", "after_each"] {
        assert!(
            test_entries
                .iter()
                .any(|e| e.kind == "attribute" && e.member_name == expected && e.target_assembly == "Acacia.Testing"),
            "missing re-exported attribute `{expected}` on acacia-test"
        );
    }
}

#[test]
fn type_aliases_after_trait_impls_emit_and_expand_aliased_type_members() {
    assert_eq!(
        parse_alias_target("acacia_physics_core::joint::Joint<acacia_core::vector::Vector2, JointType2D>"),
        Some(("acacia-physics-core".to_owned(), "Joint".to_owned()))
    );
    assert_eq!(parse_alias_target("&'static str"), None);

    let physics2d_sample = concat!(
        "pub struct acacia_physics2d::script::TriggerEvent2D\n",
        "impl acacia_ecs::event::Event for acacia_physics2d::events::TriggerEvent2D\n",
        "pub type acacia_physics2d::script::Joint2D = ",
        "acacia_physics_core::joint::Joint<acacia_core::vector::Vector2, ",
        "acacia_physics2d::components::joint::JointType2D>\n",
        "pub type acacia_physics2d::script::CharacterController2D = ",
        "acacia_physics_core::character::CharacterController<acacia_core::vector::Vector2>\n",
        "pub trait acacia_physics2d::MyTrait\n",
        "pub type acacia_physics2d::MyTrait::Item\n",
    );
    let physics_core_sample = r#"
pub struct acacia_physics_core::joint::Joint<V, T>
pub acacia_physics_core::joint::Joint::body_a: u32
pub acacia_physics_core::joint::Joint::body_b: u32
impl<V, T> acacia_physics_core::joint::Joint<V, T>
pub fn acacia_physics_core::joint::Joint::is_broken(&self) -> bool
pub struct acacia_physics_core::character::CharacterController<V>
impl<V> acacia_physics_core::character::CharacterController<V>
pub fn acacia_physics_core::character::CharacterController::move_by(&mut self, V)
"#;

    let mut core_structs = BTreeMap::new();
    core_structs.insert("Joint".to_owned(), vec!["body_a".to_owned(), "body_b".to_owned()]);
    let core_entries = parse_public_api_output_with_structs(
        "acacia-physics-core",
        "Acacia.Engine",
        physics_core_sample,
        &core_structs,
    );

    let mut script_entries: BTreeSet<_> = parse_script_api_output_with_structs(
        "acacia-physics2d",
        "Acacia.Engine",
        physics2d_sample,
        &BTreeMap::new(),
        &BTreeSet::from(["Joint2D".to_owned(), "CharacterController2D".to_owned()]),
        &DeriveAttributeCatalog::default(),
    )
    .into_iter()
    .collect();

    expand_type_aliases_with_provider(&mut script_entries, |pkg| {
        if pkg == "acacia-physics-core" {
            Ok(Some(core_entries.clone()))
        } else {
            Ok(None)
        }
    })
    .expect("expand type aliases");

    assert!(script_entries.iter().any(|e| {
        e.kind == "type_alias"
            && e.type_name == "Joint2D"
            && e.detail.contains("alias_of=acacia-physics-core::Joint")
            && e.detail.contains("alias_kind=struct")
            && e.detail.contains("pub_fields=body_a,body_b")
            && e.is_script_api
    }));
    assert!(
        script_entries
            .iter()
            .any(|e| { e.kind == "field" && e.type_name == "Joint2D" && e.member_name == "body_a" && e.is_script_api })
    );
    assert!(script_entries.iter().any(|e| {
        e.kind == "method" && e.type_name == "Joint2D" && e.member_name == "is_broken" && e.is_script_api
    }));
    assert!(script_entries.iter().any(|e| {
        e.kind == "type_alias"
            && e.type_name == "CharacterController2D"
            && e.detail.contains("alias_kind=struct")
            && e.is_script_api
    }));
    assert!(script_entries.iter().any(|e| {
        e.kind == "method" && e.type_name == "CharacterController2D" && e.member_name == "move_by" && e.is_script_api
    }));
    assert!(!script_entries.iter().any(|e| e.type_name == "Item"));
}

#[test]
fn extension_trait_rows_name_the_types_they_extend() {
    let sample = r#"
pub trait acacia_demo::event::ClipScriptExt: acacia_demo::engine::Sealed
pub fn acacia_demo::event::ClipScriptExt::restart(&self)
impl acacia_demo::ClipScriptExt for acacia_other::clip::Clip
pub fn acacia_other::clip::Clip::restart(&self)
impl acacia_demo::ClipScriptExt for acacia_other::ctx::Context<'_>
pub trait acacia_demo::Shape
impl acacia_demo::Shape for acacia_demo::Circle
"#;
    let entries = parse_public_api_output_with_structs("acacia-demo", "Acacia.Engine", sample, &BTreeMap::new());
    let detail = |name: &str| {
        let row = entries.iter().find(|e| e.kind == "trait" && e.type_name == name);
        row.map(|e| e.detail.as_str())
    };
    assert_eq!(detail("ClipScriptExt"), Some("extends=Clip,Context"));
    assert_eq!(detail("Shape"), Some(""));
    assert!(
        entries
            .iter()
            .any(|e| e.type_name == "ClipScriptExt" && e.member_name == "restart" && e.detail == "trait")
    );
}
