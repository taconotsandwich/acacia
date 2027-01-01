use super::*;
use acacia_core::{Vector2, Vector3};
use acacia_value::{Value, ValueShape};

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
fn ids_are_fnv1a_of_the_name() {
    // FNV-1a 64 reference values.
    assert_eq!(ParticleParameter::from_name("").value(), 0xcbf2_9ce4_8422_2325);
    assert_eq!(ParticleParameter::from_name("a").value(), 0xaf63_dc4c_8601_ec8c);
    assert_eq!(ParticleParameter::from_name("foobar").value(), 0x8594_4171_f739_67e8);
    assert_eq!(
        ParticleParameter::from_name("intensity"),
        ParameterDecl::new("intensity", Value::from_f32(1.0)).id()
    );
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
default = { color = { r = 1.0, g = 0.5, b = 0.25, a = 1.0 } }

[[parameters]]
name = "count"
default = { int = 3 }
"#,
    );
    assert_eq!(decls.len(), 3);
    assert_eq!(decls[0].default, Value::from_f32(2.0));
    assert_eq!(decls[1].shape(), ValueShape::Color);
    assert_eq!(decls[2].default, Value::Int(3));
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
    assert_eq!(value_to_vec4(&Value::from_f32(2.0)), Vector4::new(2.0, 0.0, 0.0, 0.0));
    assert_eq!(value_to_vec4(&Value::Int(-3)).x, -3.0);
    assert_eq!(value_to_vec4(&Value::Bool(true)).x, 1.0);
    assert_eq!(
        value_to_vec4(&Value::Vec3(Vector3::new(1.0, 2.0, 3.0))),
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
        ParameterDecl::new("a", Value::from_f32(1.0)),
        ParameterDecl::new("b", Value::Vec2(Vector2::ONE)),
    ];
    let mut overrides = ParticleParameterOverrides::new();
    overrides.set("b", Value::Vec2(Vector2::new(4.0, 5.0)));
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
    let decls = vec![ParameterDecl::new("a", Value::from_f32(1.0))];
    let mut overrides = ParticleParameterOverrides::new();
    overrides.set("a", Value::Bool(true));
    overrides.set("ghost", Value::from_f32(9.0));
    let mut values = Vec::new();
    let issues = resolve_parameters(&decls, &overrides, &mut values);
    assert_eq!(values, vec![Vector4::new(1.0, 0.0, 0.0, 0.0)]);
    assert!(issues.contains(&OverrideIssue::TypeMismatch {
        name: "a".into(),
        declared: ValueShape::Float,
        given: ValueShape::Bool,
    }));
    assert!(issues.contains(&OverrideIssue::Undeclared("ghost".into())));

    overrides.set("a", Value::from_f32(f32::NAN));
    let issues = resolve_parameters(&decls, &overrides, &mut values);
    assert_eq!(values[0].x, 1.0);
    assert!(issues.contains(&OverrideIssue::NonFinite("a".into())));
}

#[test]
fn overrides_can_be_replaced_and_removed() {
    let mut overrides = ParticleParameterOverrides::new();
    let id = ParticleParameter::from_name("a");
    overrides.set("a", Value::from_f32(1.0));
    overrides.set("a", Value::from_f32(2.0));
    assert_eq!(overrides.get(id), Some(Value::from_f32(2.0)));
    assert_eq!(overrides.iter().count(), 1);
    assert!(overrides.remove(id));
    assert!(!overrides.remove(id));
    assert!(overrides.is_empty());
}
