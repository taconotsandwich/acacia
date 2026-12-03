//! The check that a captured command holds only finite numbers.

use serde::Serialize;

use super::Finite;

#[test]
fn a_non_finite_number_is_refused_with_a_message_that_says_so() {
    assert!((0.5f32, [1.0f64, -2.0]).serialize(Finite).is_ok());
    for refused in [f32::NAN, f32::INFINITY] {
        let error = (0.5f32, refused).serialize(Finite).unwrap_err();
        assert!(error.to_string().contains("non-finite"), "{error}");
    }
}
