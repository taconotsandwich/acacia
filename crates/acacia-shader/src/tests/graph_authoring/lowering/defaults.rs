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
