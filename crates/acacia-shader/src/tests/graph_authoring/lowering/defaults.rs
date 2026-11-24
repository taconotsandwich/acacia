use super::*;

#[test]
fn numeric_defaults_preserve_exact_authored_types() {
    assert_eq!(
        numeric_default(&GraphValue::F64(0.5), PortType::Float).unwrap(),
        PropertyDefault::Float(0.5)
    );
    assert_eq!(
        numeric_default(&GraphValue::Vec2([1.0, 2.0]), PortType::Vec2).unwrap(),
        PropertyDefault::Vec2([1.0, 2.0])
    );
    assert_eq!(
        numeric_default(&GraphValue::Vec3([1.0, 2.0, 3.0]), PortType::Vec3).unwrap(),
        PropertyDefault::Vec3([1.0, 2.0, 3.0])
    );
    assert_eq!(
        numeric_default(&GraphValue::Vec4([1.0, 2.0, 3.0, 4.0]), PortType::Vec4,).unwrap(),
        PropertyDefault::Vec4([1.0, 2.0, 3.0, 4.0])
    );
    assert_eq!(
        numeric_default(&GraphValue::Color([0.1, 0.2, 0.3, 1.0]), PortType::Color,).unwrap(),
        PropertyDefault::Color([0.1, 0.2, 0.3, 1.0])
    );
    assert_eq!(
        numeric_default(&GraphValue::I64(-7), PortType::Int).unwrap(),
        PropertyDefault::Int(-7)
    );
    assert_eq!(
        numeric_default(&GraphValue::U64(u64::from(u32::MAX)), PortType::UInt).unwrap(),
        PropertyDefault::UInt(u32::MAX)
    );
    assert_eq!(
        numeric_default(&GraphValue::Bool(true), PortType::Bool).unwrap(),
        PropertyDefault::Bool(true)
    );
}

#[test]
fn integer_defaults_reject_values_outside_their_word() {
    for value in [i64::from(i32::MAX) + 1, i64::from(i32::MIN) - 1] {
        assert!(matches!(
            numeric_default(&GraphValue::I64(value), PortType::Int),
            Err(DefaultValueError::OutOfRange)
        ));
    }
    assert!(matches!(
        numeric_default(&GraphValue::U64(u64::from(u32::MAX) + 1), PortType::UInt),
        Err(DefaultValueError::OutOfRange)
    ));
}

#[test]
fn integer_and_bool_defaults_reject_other_tags() {
    for (value, ty) in [
        (GraphValue::U64(3), PortType::Int),
        (GraphValue::F64(3.0), PortType::Int),
        (GraphValue::I64(3), PortType::UInt),
        (GraphValue::U64(1), PortType::Bool),
        (GraphValue::Bool(true), PortType::Float),
    ] {
        assert!(
            matches!(numeric_default(&value, ty), Err(DefaultValueError::WrongType)),
            "{value:?} as {ty:?}"
        );
    }
}

#[test]
fn integer_and_bool_port_defaults_lower_to_typed_constants() {
    let mut port = crate::shader_graph_node_kinds()
        .into_iter()
        .find(|kind| kind.reference.key.as_str() == Keys::NODE_NOISE_VALUE)
        .unwrap()
        .instantiate([0.0, 0.0], None)
        .unwrap()
        .ports
        .remove(0);
    for (value, ty, kind) in [
        (GraphValue::I64(-2), PortType::Int, NodeKind::ConstInt(-2)),
        (GraphValue::U64(9), PortType::UInt, NodeKind::ConstUInt(9)),
        (GraphValue::Bool(true), PortType::Bool, NodeKind::ConstBool(true)),
    ] {
        port.default_value = Some(value);
        assert_eq!(port_default(&port, ty).unwrap(), Some(kind));
    }
    port.default_value = Some(GraphValue::I64(i64::MAX));
    assert_eq!(
        port_default(&port, PortType::Int).unwrap_err().code,
        "shader.port_default_value"
    );
}

#[test]
fn numeric_defaults_reject_cross_tags_and_f32_overflow() {
    assert!(matches!(
        numeric_default(&GraphValue::Vec4([0.1, 0.2, 0.3, 1.0]), PortType::Color,),
        Err(DefaultValueError::WrongType)
    ));
    assert!(matches!(
        numeric_default(&GraphValue::Vec2([f64::MAX, 0.0]), PortType::Vec2,),
        Err(DefaultValueError::NotFinite)
    ));
}

#[test]
fn mesh_uv_default_marker_is_only_valid_on_vec2_inputs() {
    let mut port = crate::shader_graph_node_kinds()
        .into_iter()
        .find(|kind| kind.reference.key.as_str() == Keys::NODE_NOISE_VALUE)
        .unwrap()
        .instantiate([0.0, 0.0], None)
        .unwrap()
        .ports
        .remove(0);
    assert_eq!(port_default(&port, PortType::Vec2).unwrap(), Some(NodeKind::VertexUV));
    assert_eq!(
        port_default(&port, PortType::Float).unwrap_err().code,
        "shader.port_default_type"
    );
    port.direction = PortDirection::Output;
    assert_eq!(
        port_default(&port, PortType::Vec2).unwrap_err().code,
        "shader.port_default_direction"
    );
    port.direction = PortDirection::Input;
    port.default_value = Some(GraphValue::Enum(
        acacia_graph::descriptor("acacia.shader.default.unknown").unwrap().key,
    ));
    assert_eq!(
        port_default(&port, PortType::Vec2).unwrap_err().code,
        "shader.port_default_type"
    );
}
