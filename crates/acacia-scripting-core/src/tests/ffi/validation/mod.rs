use super::*;
use crate::error_buffer::peek_last_error;

#[test]
fn non_negative_passes_zero_and_positive_finite_values_through() {
    assert_eq!(require_non_negative(0.0, "radius"), Ok(0.0));
    assert_eq!(require_non_negative(2.5, "radius"), Ok(2.5));
}

#[test]
fn non_negative_rejects_negative_and_non_finite_values_with_a_diagnostic() {
    for value in [-0.5, f32::NAN, f32::INFINITY] {
        assert_eq!(require_non_negative(value, "radius"), Err(StatusCode::InvalidArgument));
        assert_eq!(peek_last_error(), "radius must be finite and non-negative");
    }
}
