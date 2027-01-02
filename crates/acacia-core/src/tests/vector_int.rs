use alloc::string::ToString;

use crate::{Vector2, Vector2Int, Vector3, Vector3Int};

#[test]
fn operators_and_choices_work_component_by_component() {
    let a = Vector3Int::new(1, -2, 3);
    let b = Vector3Int::new(4, 5, -6);
    assert_eq!(a + b, Vector3Int::new(5, 3, -3));
    assert_eq!(a - b, Vector3Int::new(-3, -7, 9));
    assert_eq!(a * 2, Vector3Int::new(2, -4, 6));
    assert_eq!(-a, Vector3Int::new(-1, 2, -3));
    assert_eq!(a.min(b), Vector3Int::new(1, -2, -6));
    assert_eq!(a.max(b), Vector3Int::new(4, 5, 3));
    let mut c = a;
    c += b;
    c -= a;
    assert_eq!(c, b);
    assert_eq!(Vector2Int::UP + Vector2Int::RIGHT, Vector2Int::ONE);
    assert_eq!(
        Vector3Int::UP + Vector3Int::RIGHT + Vector3Int::FORWARD,
        Vector3Int::ONE
    );
}

#[test]
fn floats_round_down_and_integers_convert() {
    assert_eq!(
        Vector2Int::floor_to_int(Vector2::new(1.9, -0.1)),
        Vector2Int::new(1, -1)
    );
    assert_eq!(
        Vector3Int::floor_to_int(Vector3::new(1.0, -1.5, 2.5)),
        Vector3Int::new(1, -2, 2)
    );
    assert_eq!(Vector2Int::new(3, -4).to_vector2(), Vector2::new(3.0, -4.0));
    assert_eq!(Vector3Int::new(3, -4, 5).to_vector3(), Vector3::new(3.0, -4.0, 5.0));
    assert_eq!(<[i32; 2]>::from(Vector2Int::from([7, 8])), [7, 8]);
}

#[test]
#[should_panic(expected = "is not finite")]
fn a_vector_that_is_not_finite_has_no_cell() {
    Vector2Int::floor_to_int(Vector2::new(f32::NAN, 0.0));
}

#[test]
fn a_vector_prints_its_type_and_components() {
    assert_eq!(Vector2Int::new(1, -2).to_string(), "Vector2Int(1, -2)");
    assert_eq!(Vector3Int::new(1, -2, 3).to_string(), "Vector3Int(1, -2, 3)");
}
