use super::PhysicsWorld3D;
use crate::components::{CombineMode3D, PhysicsMaterial3D};

#[test]
fn compute_contact_material_average() {
    let a = PhysicsMaterial3D {
        friction: 0.4,
        restitution: 0.2,
        friction_combine: CombineMode3D::Average,
        restitution_combine: CombineMode3D::Average,
    };
    let b = PhysicsMaterial3D {
        friction: 0.6,
        restitution: 0.4,
        friction_combine: CombineMode3D::Average,
        restitution_combine: CombineMode3D::Average,
    };
    let (f, r) = PhysicsWorld3D::compute_contact_material(&a, &b);
    assert!(
        (f - 0.5).abs() < 1e-6,
        "friction average should be 0.5, got {f}"
    );
    assert!(
        (r - 0.3).abs() < 1e-6,
        "restitution average should be 0.3, got {r}"
    );
}

#[test]
fn compute_contact_material_maximum_wins_over_minimum() {
    let a = PhysicsMaterial3D {
        friction: 0.9,
        restitution: 0.1,
        friction_combine: CombineMode3D::Maximum,
        restitution_combine: CombineMode3D::Minimum,
    };
    let b = PhysicsMaterial3D {
        friction: 0.3,
        restitution: 0.8,
        friction_combine: CombineMode3D::Minimum,
        restitution_combine: CombineMode3D::Maximum,
    };
    let (f, r) = PhysicsWorld3D::compute_contact_material(&a, &b);
    assert!(
        (f - 0.9).abs() < 1e-6,
        "Maximum mode should pick 0.9, got {f}"
    );
    assert!(
        (r - 0.8).abs() < 1e-6,
        "Maximum mode should pick 0.8, got {r}"
    );
}

#[test]
fn compute_contact_material_multiply() {
    let a = PhysicsMaterial3D {
        friction: 0.5,
        restitution: 0.5,
        friction_combine: CombineMode3D::Multiply,
        restitution_combine: CombineMode3D::Multiply,
    };
    let b = PhysicsMaterial3D {
        friction: 0.4,
        restitution: 0.6,
        friction_combine: CombineMode3D::Multiply,
        restitution_combine: CombineMode3D::Multiply,
    };
    let (f, r) = PhysicsWorld3D::compute_contact_material(&a, &b);
    assert!(
        (f - 0.2).abs() < 1e-6,
        "Multiply mode should yield 0.2, got {f}"
    );
    assert!(
        (r - 0.3).abs() < 1e-6,
        "Multiply mode should yield 0.3, got {r}"
    );
}
