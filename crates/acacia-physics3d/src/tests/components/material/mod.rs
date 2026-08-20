use super::*;

#[test]
fn material_defaults() {
    let mat = PhysicsMaterial3D::default();
    assert_eq!(mat.friction, 0.5);
    assert_eq!(mat.restitution, 0.0);
    assert_eq!(mat.friction_combine, CombineMode3D::Average);
    assert_eq!(mat.restitution_combine, CombineMode3D::Average);
}

#[test]
fn combine_mode_priority_order() {
    assert!(CombineMode3D::Maximum.priority() > CombineMode3D::Multiply.priority());
    assert!(CombineMode3D::Multiply.priority() > CombineMode3D::Minimum.priority());
    assert!(CombineMode3D::Minimum.priority() > CombineMode3D::Average.priority());
}

#[test]
fn resolve_average() {
    let result =
        PhysicsMaterial3D::resolve(0.4, CombineMode3D::Average, 0.6, CombineMode3D::Average);
    assert!((result - 0.5).abs() < f32::EPSILON);
}

#[test]
fn resolve_maximum_wins_over_average() {
    let a = PhysicsMaterial3D {
        friction: 0.2,
        friction_combine: CombineMode3D::Maximum,
        ..Default::default()
    };
    let b = PhysicsMaterial3D {
        friction: 0.8,
        friction_combine: CombineMode3D::Average,
        ..Default::default()
    };
    let result = PhysicsMaterial3D::resolve_friction(&a, &b);
    assert!((result - 0.8).abs() < f32::EPSILON);
}

#[test]
fn resolve_multiply() {
    let result =
        PhysicsMaterial3D::resolve(0.5, CombineMode3D::Multiply, 0.4, CombineMode3D::Multiply);
    assert!((result - 0.2).abs() < f32::EPSILON);
}

#[test]
fn resolve_minimum() {
    let result =
        PhysicsMaterial3D::resolve(0.3, CombineMode3D::Minimum, 0.7, CombineMode3D::Minimum);
    assert!((result - 0.3).abs() < f32::EPSILON);
}

#[test]
fn material_serde_round_trip() {
    let mat = PhysicsMaterial3D {
        friction: 0.3,
        restitution: 0.8,
        friction_combine: CombineMode3D::Maximum,
        restitution_combine: CombineMode3D::Multiply,
    };
    let json = serde_json::to_string(&mat).unwrap();
    let deserialized: PhysicsMaterial3D = serde_json::from_str(&json).unwrap();
    assert_eq!(mat, deserialized);
}
