use super::*;

const FULL_SAMPLE: &str = r#"
    [timeline]
    namespace = "Acacia.Engine.Timeline"

    [[track_types]]
    name = "Transform3DPosition"
    target_component = "Transform3D"
    target_property = "translation"
    value_type = "Vec3"
    binder = "Transform3DPositionBinder"

    [[track_types]]
    name = "Activation"
    builtin = true
    binder = "ActivationBinder"
"#;

#[test]
fn parses_typed_and_builtin_tracks() {
    let api = parse(FULL_SAMPLE, "test".into()).expect("parse ok");

    assert_eq!(api.timeline.namespace, "Acacia.Engine.Timeline");
    assert_eq!(api.track_types.len(), 2);

    let pos = &api.track_types[0];
    assert_eq!(pos.name, "Transform3DPosition");
    assert_eq!(pos.target_component.as_deref(), Some("Transform3D"));
    assert_eq!(pos.target_property.as_deref(), Some("translation"));
    assert_eq!(pos.value_type.as_deref(), Some("Vec3"));
    assert_eq!(pos.binder, "Transform3DPositionBinder");
    assert!(!pos.builtin);
    assert!(pos.public);

    let act = &api.track_types[1];
    assert_eq!(act.name, "Activation");
    assert!(act.builtin);
    assert!(act.public);
    assert!(act.target_component.is_none());
    assert!(act.value_type.is_none());
}

#[test]
fn parses_internal_binder_visibility() {
    let api = parse(
        r#"
        [[track_types]]
        name = "Transform2DPosition"
        target_component = "Transform2D"
        target_property = "translation"
        value_type = "Vec2"
        binder = "Transform2DPositionBinder"
        public = false
        "#,
        "test".into(),
    )
    .expect("parse ok");

    assert!(!api.track_types[0].public);
}

#[test]
fn empty_settings_falls_back_to_default_namespace() {
    let api = parse(
        r#"
        [[track_types]]
        name = "X"
        builtin = true
        binder = "XBinder"
        "#,
        "test".into(),
    )
    .expect("parse ok");

    assert_eq!(effective_namespace(&api), "Acacia.Engine.Timeline");
}

#[test]
fn missing_binder_field_is_a_parse_error() {
    let result = parse(
        r#"
        [[track_types]]
        name = "NoBinder"
        "#,
        "test".into(),
    );
    assert!(result.is_err(), "missing binder should fail to parse");
}

#[test]
fn shipped_timeline_toml_parses() {
    // Loads the actual file the build pipeline consumes. Keeps the on-disk and parsed
    // shapes from drifting apart.
    let crate_root = env!("CARGO_MANIFEST_DIR");
    let path = std::path::Path::new(crate_root).join("api/timeline/timeline.toml");
    let api = load(&path).expect("shipped timeline.toml must parse");
    assert!(api.track_types.len() >= 7, "expected at least 7 built-in track types");
    assert!(api.track_types.iter().any(|t| t.name == "Transform3DPosition"));
    assert!(api.track_types.iter().any(|t| t.name == "Audio"));
}
