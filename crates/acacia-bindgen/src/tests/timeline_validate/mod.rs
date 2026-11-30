use super::*;
use crate::timeline_loader::parse;

fn parse_api(toml: &str) -> TimelineApi {
    parse(toml, "test".into()).unwrap()
}

#[test]
fn shipped_timeline_toml_validates_clean() {
    let crate_root = env!("CARGO_MANIFEST_DIR");
    let path = std::path::Path::new(crate_root).join("api/timeline/timeline.toml");
    let api = crate::timeline_loader::load(&path).unwrap();
    let diagnostics = validate(&api);
    let (errors, _) = partition(&diagnostics);
    assert!(
        errors.is_empty(),
        "shipped timeline.toml must produce no errors; got: {:?}",
        errors
    );
}

#[test]
fn duplicate_track_names_emit_error() {
    let api = parse_api(
        r#"
        [[track_types]]
        name = "Pos"
        builtin = true
        binder = "FirstBinder"

        [[track_types]]
        name = "Pos"
        builtin = true
        binder = "SecondBinder"
        "#,
    );
    let d = validate(&api);
    assert!(
        d.iter()
            .any(|e| matches!(e.severity, Severity::Error) && e.message.contains("duplicate track type name"))
    );
}

#[test]
fn missing_value_type_on_non_builtin_emits_error() {
    let api = parse_api(
        r#"
        [[track_types]]
        name = "Custom"
        target_component = "MyComponent"
        target_property = "field"
        binder = "CustomBinder"
        "#,
    );
    let d = validate(&api);
    assert!(
        d.iter()
            .any(|e| matches!(e.severity, Severity::Error) && e.message.contains("missing 'value_type'"))
    );
}

#[test]
fn missing_target_component_on_non_builtin_emits_error() {
    let api = parse_api(
        r#"
        [[track_types]]
        name = "Custom"
        value_type = "Vec3"
        binder = "CustomBinder"
        "#,
    );
    let d = validate(&api);
    assert!(
        d.iter()
            .any(|e| matches!(e.severity, Severity::Error) && e.message.contains("'target_component'"))
    );
}

#[test]
fn transform_translation_with_quat_value_type_emits_error() {
    let api = parse_api(
        r#"
        [[track_types]]
        name = "WrongType"
        target_component = "Transform3D"
        target_property = "translation"
        value_type = "Quat"
        binder = "WrongBinder"
        "#,
    );
    let d = validate(&api);
    assert!(d.iter().any(|e| {
        matches!(e.severity, Severity::Error) && e.message.contains("which is Vec3, but value_type is 'Quat'")
    }));
}

#[test]
fn shared_binder_emits_warning() {
    let api = parse_api(
        r#"
        [[track_types]]
        name = "A"
        builtin = true
        binder = "Shared"

        [[track_types]]
        name = "B"
        builtin = true
        binder = "Shared"
        "#,
    );
    let d = validate(&api);
    assert!(
        d.iter()
            .any(|e| matches!(e.severity, Severity::Warning) && e.message.contains("is shared by track types"))
    );
}

#[test]
fn unsupported_codegen_track_emits_error() {
    let api = parse_api(
        r#"
        [[track_types]]
        name = "Unsupported"
        builtin = true
        binder = "UnsupportedBinder"
        "#,
    );
    let d = validate(&api);
    assert!(
        d.iter()
            .any(|e| matches!(e.severity, Severity::Error) && e.message.contains("no generated binder template"))
    );
}

#[test]
fn partition_separates_errors_and_warnings() {
    let api = parse_api(
        r#"
        [[track_types]]
        name = "X"
        builtin = true
        binder = "Shared"

        [[track_types]]
        name = "X"
        builtin = true
        binder = "Shared"
        "#,
    );
    let d = validate(&api);
    let (errors, warnings) = partition(&d);
    assert!(!errors.is_empty());
    assert!(!warnings.is_empty());
}
