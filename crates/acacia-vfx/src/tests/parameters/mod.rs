use super::*;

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
    assert_eq!(ParameterId::from_name("").raw(), 0xcbf2_9ce4_8422_2325);
    assert_eq!(ParameterId::from_name("a").raw(), 0xaf63_dc4c_8601_ec8c);
    assert_eq!(
        ParameterId::from_name("foobar").raw(),
        0x8594_4171_f739_67e8
    );
    assert_eq!(
        ParameterId::from_name("intensity"),
        ParameterDecl::new("intensity", ParameterValue::Float(1.0)).id()
    );
}

#[test]
fn declarations_parse_with_typed_defaults() {
    let decls = parse_decls(
        r#"
[[parameters]]
name = "intensity"
default = { type = "Float", value = 2.0 }

[[parameters]]
name = "tint"
default = { type = "Color", value = [1.0, 0.5, 0.25, 1.0] }

[[parameters]]
name = "count"
default = { type = "Int", value = 3 }
"#,
    );
    assert_eq!(decls.len(), 3);
    assert_eq!(decls[0].default, ParameterValue::Float(2.0));
    assert_eq!(decls[1].kind(), ParameterKind::Color);
    assert_eq!(decls[2].default, ParameterValue::Int(3));
}

#[test]
fn unknown_declaration_fields_are_rejected() {
    let source = r#"
[[parameters]]
name = "x"
default = { type = "Float", value = 1.0 }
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
        ParameterValue::Float(2.0).to_vec4(),
        Vec4::new(2.0, 0.0, 0.0, 0.0)
    );
    assert_eq!(ParameterValue::Int(-3).to_vec4().x, -3.0);
    assert_eq!(ParameterValue::Bool(true).to_vec4().x, 1.0);
    assert_eq!(
        ParameterValue::Vec3(Vec3::new(1.0, 2.0, 3.0)).to_vec4(),
        Vec4::new(1.0, 2.0, 3.0, 0.0)
    );
}

#[test]
fn binding_compatibility_follows_component_counts() {
    assert!(ParameterKind::Float.binds_to(1));
    assert!(ParameterKind::Int.binds_to(1));
    assert!(ParameterKind::Bool.binds_to(1));
    assert!(!ParameterKind::Float.binds_to(3));
    assert!(ParameterKind::Vec3.binds_to(3));
    assert!(!ParameterKind::Vec3.binds_to(4));
    assert!(ParameterKind::Color.binds_to(4));
}

#[test]
fn overrides_win_over_defaults_when_their_type_matches() {
    let decls = vec![
        ParameterDecl::new("a", ParameterValue::Float(1.0)),
        ParameterDecl::new("b", ParameterValue::Vec2(Vec2::ONE)),
    ];
    let mut overrides = ParameterOverrides::new();
    overrides.set("b", ParameterValue::Vec2(Vec2::new(4.0, 5.0)));
    let mut values = Vec::new();
    let issues = resolve_parameters(&decls, &overrides, &mut values);
    assert!(issues.is_empty());
    assert_eq!(
        values,
        vec![Vec4::new(1.0, 0.0, 0.0, 0.0), Vec4::new(4.0, 5.0, 0.0, 0.0)]
    );
}

#[test]
fn invalid_overrides_fall_back_to_the_default_and_are_reported() {
    let decls = vec![ParameterDecl::new("a", ParameterValue::Float(1.0))];
    let mut overrides = ParameterOverrides::new();
    overrides.set("a", ParameterValue::Bool(true));
    overrides.set("ghost", ParameterValue::Float(9.0));
    let mut values = Vec::new();
    let issues = resolve_parameters(&decls, &overrides, &mut values);
    assert_eq!(values, vec![Vec4::new(1.0, 0.0, 0.0, 0.0)]);
    assert!(issues.contains(&OverrideIssue::TypeMismatch {
        name: "a".into(),
        declared: ParameterKind::Float,
        given: ParameterKind::Bool,
    }));
    assert!(issues.contains(&OverrideIssue::Undeclared("ghost".into())));

    overrides.set("a", ParameterValue::Float(f32::NAN));
    let issues = resolve_parameters(&decls, &overrides, &mut values);
    assert_eq!(values[0].x, 1.0);
    assert!(issues.contains(&OverrideIssue::NonFinite("a".into())));
}

#[test]
fn overrides_can_be_replaced_and_removed() {
    let mut overrides = ParameterOverrides::new();
    let id = ParameterId::from_name("a");
    overrides.set("a", ParameterValue::Float(1.0));
    overrides.set("a", ParameterValue::Float(2.0));
    assert_eq!(overrides.get(id), Some(ParameterValue::Float(2.0)));
    assert_eq!(overrides.iter().count(), 1);
    assert!(overrides.remove(id));
    assert!(!overrides.remove(id));
    assert!(overrides.is_empty());
}
