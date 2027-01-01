use super::*;
use acacia_core::{Vector2, Vector3};
use acacia_value::ValueShape;

fn parse_decls(source: &str) -> Vec<ParameterDecl> {
    #[derive(Deserialize)]
    struct Doc {
        parameters: Vec<ParameterDecl>,
    }
    let value = toml::from_str::<acacia_binary::Value>(source).expect("toml parses");
    acacia_binary::from_value::<Doc>(value)
        .expect("declarations parse")
        .parameters
}

#[test]
fn a_key_is_its_name() {
    let key = ParticleParameter::new("intensity");
    assert_eq!(key.name(), "intensity");
    assert_eq!(key, ParticleParameter::new("intensity"));
    assert_ne!(key, ParticleParameter::new("Intensity"));
}

#[test]
fn declarations_parse_with_typed_defaults() {
    let decls = parse_decls(
        r#"
[[parameters]]
name = "intensity"
default = { float = 2.0 }

[[parameters]]
name = "tint"
default = { color = { r = 4.0, g = 0.5, b = 0.25, a = 1.0 } }

[[parameters]]
name = "count"
default = { int = 3 }
"#,
    );
    assert_eq!(decls.len(), 3);
    assert_eq!(decls[0].default, ParameterValue::Float(2.0));
    assert_eq!(
        decls[1].default,
        ParameterValue::Color(Vector4::new(4.0, 0.5, 0.25, 1.0))
    );
    assert_eq!(decls[1].shape(), ValueShape::Color);
    assert_eq!(decls[2].default, ParameterValue::Int(3));
}

#[test]
fn unknown_declaration_fields_are_rejected() {
    let source = r#"
[[parameters]]
name = "x"
default = { float = 1.0 }
min = 0.0
"#;
    let value = toml::from_str::<acacia_binary::Value>(source).unwrap();
    #[derive(Deserialize, Debug)]
    #[allow(dead_code)]
    struct Doc {
        parameters: Vec<ParameterDecl>,
    }
    assert!(acacia_binary::from_value::<Doc>(value).is_err());
}

#[test]
fn values_pack_into_four_floats() {
    assert_eq!(
        value_to_vec4(ParameterValue::Float(2.0)),
        Vector4::new(2.0, 0.0, 0.0, 0.0)
    );
    assert_eq!(value_to_vec4(ParameterValue::Int(-3)).x, -3.0);
    assert_eq!(value_to_vec4(ParameterValue::Bool(true)).x, 1.0);
    assert_eq!(
        value_to_vec4(ParameterValue::Vector3(Vector3::new(1.0, 2.0, 3.0))),
        Vector4::new(1.0, 2.0, 3.0, 0.0)
    );
}

#[test]
fn binding_compatibility_follows_component_counts() {
    assert!(binds_to(ValueShape::Float, 1));
    assert!(binds_to(ValueShape::Int, 1));
    assert!(binds_to(ValueShape::Bool, 1));
    assert!(!binds_to(ValueShape::Float, 3));
    assert!(binds_to(ValueShape::Vec3, 3));
    assert!(!binds_to(ValueShape::Vec3, 4));
    assert!(binds_to(ValueShape::Color, 4));
}

#[test]
fn overrides_win_over_defaults_when_their_type_matches() {
    let decls = vec![
        ParameterDecl::new("a", ParameterValue::Float(1.0)),
        ParameterDecl::new("b", ParameterValue::Vector2(Vector2::ONE)),
    ];
    let mut overrides = ParticleParameterOverrides::new();
    overrides.set("b", ParameterValue::Vector2(Vector2::new(4.0, 5.0)));
    let mut values = Vec::new();
    let issues = resolve_parameters(&decls, &overrides, &mut values);
    assert!(issues.is_empty());
    assert_eq!(
        values,
        vec![Vector4::new(1.0, 0.0, 0.0, 0.0), Vector4::new(4.0, 5.0, 0.0, 0.0)]
    );
}

#[test]
fn invalid_overrides_fall_back_to_the_default_and_are_reported() {
    let decls = vec![ParameterDecl::new("a", ParameterValue::Float(1.0))];
    let mut overrides = ParticleParameterOverrides::new();
    overrides.set("a", ParameterValue::Bool(true));
    overrides.set("ghost", ParameterValue::Float(9.0));
    let mut values = Vec::new();
    let issues = resolve_parameters(&decls, &overrides, &mut values);
    assert_eq!(values, vec![Vector4::new(1.0, 0.0, 0.0, 0.0)]);
    assert!(issues.contains(&OverrideIssue::TypeMismatch {
        name: "a".into(),
        declared: ValueShape::Float,
        given: ValueShape::Bool,
    }));
    assert!(issues.contains(&OverrideIssue::Undeclared("ghost".into())));

    overrides.set("a", ParameterValue::Float(f32::NAN));
    let issues = resolve_parameters(&decls, &overrides, &mut values);
    assert_eq!(values[0].x, 1.0);
    assert!(issues.contains(&OverrideIssue::NonFinite("a".into())));
}

#[test]
fn overrides_can_be_replaced_and_removed() {
    let mut overrides = ParticleParameterOverrides::new();
    overrides.set("a", ParameterValue::Float(1.0));
    overrides.set("a", ParameterValue::Float(2.0));
    assert_eq!(overrides.get("a"), Some(ParameterValue::Float(2.0)));
    assert_eq!(overrides.iter().count(), 1);
    assert!(overrides.remove("a"));
    assert!(!overrides.remove("a"));
    assert!(overrides.is_empty());
}
