use super::*;
use PortType::*;

#[test]
fn unifies_scalar_with_vector() {
    assert_eq!(unify(Float, Vec3), Some(Vec3));
    assert_eq!(unify(Vec3, Float), Some(Vec3));
    assert_eq!(unify(Vec4, Color), Some(Vec4));
}

#[test]
fn rejects_incompatible_vectors() {
    assert_eq!(unify(Vec2, Vec3), None);
}

#[test]
fn splats_float_to_vec3() {
    let (e, warn) = coerce_expr("x", Float, Vec3).unwrap();
    assert_eq!(e, "vec3<f32>(x)");
    assert!(!warn);
}

#[test]
fn truncates_vec4_to_vec3() {
    let (e, warn) = coerce_expr("c", Vec4, Vec3).unwrap();
    assert_eq!(e, "(c).xyz");
    assert!(!warn);
}

#[test]
fn narrowing_to_scalar_warns() {
    let (_e, warn) = coerce_expr("v", Vec3, Float).unwrap();
    assert!(warn);
}

#[test]
fn integers_and_bools_read_as_floats_without_loss() {
    for from in [Int, UInt, Bool] {
        assert_eq!(
            coerce_expr("p", from, Float),
            Some(("f32(p)".to_owned(), false)),
            "{from:?}"
        );
    }
    assert_eq!(coerce_expr("p", Bool, Int), None);
    assert_eq!(coerce_expr("p", Float, Bool), None);
}

#[test]
fn no_matrix_vector_conversion() {
    assert!(coerce_expr("m", Mat3, Vec3).is_none());
}

#[test]
fn widens_vec3_to_an_opaque_vec4() {
    assert_eq!(
        coerce_expr("v", Vec3, Vec4),
        Some(("vec4<f32>(v, 1.0)".to_string(), false))
    );
}
