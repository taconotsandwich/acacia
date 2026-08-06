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
