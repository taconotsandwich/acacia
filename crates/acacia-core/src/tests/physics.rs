use super::*;

#[test]
fn body_type_default_and_from_u8() {
    assert_eq!(BodyType::default(), BodyType::Dynamic);
    assert_eq!(BodyType::from_u8(0), Some(BodyType::Dynamic));
    assert_eq!(BodyType::from_u8(1), Some(BodyType::Kinematic));
    assert_eq!(BodyType::from_u8(2), Some(BodyType::Static));
    assert_eq!(BodyType::from_u8(3), None);
}

#[test]
fn combine_mode_priority_resolve_and_from_u8() {
    assert!(CombineMode::Maximum.priority() > CombineMode::Multiply.priority());
    assert!(CombineMode::Multiply.priority() > CombineMode::Minimum.priority());
    assert!(CombineMode::Minimum.priority() > CombineMode::Average.priority());

    assert_eq!(CombineMode::from_u8(0), Some(CombineMode::Average));
    assert_eq!(CombineMode::from_u8(1), Some(CombineMode::Minimum));
    assert_eq!(CombineMode::from_u8(2), Some(CombineMode::Maximum));
    assert_eq!(CombineMode::from_u8(3), Some(CombineMode::Multiply));
    assert_eq!(CombineMode::from_u8(4), None);

    assert!((CombineMode::resolve(0.2, CombineMode::Maximum, 0.8, CombineMode::Average) - 0.8).abs() < f32::EPSILON);
}

#[test]
fn combine_mode_resolve_applies_the_higher_priority_rule() {
    assert_eq!(
        CombineMode::resolve(0.25, CombineMode::Average, 0.75, CombineMode::Average),
        0.5
    );
    assert_eq!(
        CombineMode::resolve(0.25, CombineMode::Average, 0.75, CombineMode::Minimum),
        0.25
    );
    assert_eq!(
        CombineMode::resolve(0.5, CombineMode::Multiply, 0.75, CombineMode::Minimum),
        0.375
    );
    assert_eq!(
        CombineMode::resolve(0.5, CombineMode::Multiply, 0.75, CombineMode::Maximum),
        0.75
    );
}
