use super::*;

#[test]
fn material_defaults() {
    let mat = PhysicsMaterial2D::default();
    assert_eq!(mat.friction, 0.5);
    assert_eq!(mat.restitution, 0.0);
    assert_eq!(mat.friction_combine, CombineMode2D::Average);
    assert_eq!(mat.restitution_combine, CombineMode2D::Average);
}

#[test]
fn combine_mode_priority_order() {
    assert!(CombineMode2D::Maximum.priority() > CombineMode2D::Multiply.priority());
    assert!(CombineMode2D::Multiply.priority() > CombineMode2D::Minimum.priority());
    assert!(CombineMode2D::Minimum.priority() > CombineMode2D::Average.priority());
}

#[test]
fn resolve_average() {
    let result =
        PhysicsMaterial2D::resolve(0.4, CombineMode2D::Average, 0.6, CombineMode2D::Average);
    assert!((result - 0.5).abs() < f32::EPSILON);
}

#[test]
fn resolve_maximum_wins_over_average() {
    let a = PhysicsMaterial2D {
        friction: 0.2,
        friction_combine: CombineMode2D::Maximum,
        ..Default::default()
    };
    let b = PhysicsMaterial2D {
        friction: 0.8,
        friction_combine: CombineMode2D::Average,
        ..Default::default()
    };
    let result = PhysicsMaterial2D::resolve_friction(&a, &b);
    assert!((result - 0.8).abs() < f32::EPSILON);
}

#[test]
fn resolve_multiply() {
    let result =
        PhysicsMaterial2D::resolve(0.5, CombineMode2D::Multiply, 0.4, CombineMode2D::Multiply);
    assert!((result - 0.2).abs() < f32::EPSILON);
}

#[test]
fn resolve_minimum() {
    let result =
        PhysicsMaterial2D::resolve(0.3, CombineMode2D::Minimum, 0.7, CombineMode2D::Minimum);
    assert!((result - 0.3).abs() < f32::EPSILON);
}

#[test]
fn material_serde_round_trip() {
    let mat = PhysicsMaterial2D {
        friction: 0.3,
        restitution: 0.8,
        friction_combine: CombineMode2D::Maximum,
        restitution_combine: CombineMode2D::Multiply,
    };
    let json = serde_json::to_string(&mat).unwrap();
    let deserialized: PhysicsMaterial2D = serde_json::from_str(&json).unwrap();
    assert_eq!(mat, deserialized);
}
