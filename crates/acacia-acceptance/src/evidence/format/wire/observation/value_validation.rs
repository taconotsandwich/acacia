use super::WireObservationValue;

pub(super) fn less_than_or_equal(
    left: &WireObservationValue,
    right: &WireObservationValue,
) -> bool {
    match (left, right) {
        (WireObservationValue::I64(left), WireObservationValue::I64(right)) => left <= right,
        (WireObservationValue::U64(left), WireObservationValue::U64(right)) => left <= right,
        (WireObservationValue::F32Bits(left), WireObservationValue::F32Bits(right)) => {
            let left = f32::from_bits(*left);
            let right = f32::from_bits(*right);
            left.is_finite() && right.is_finite() && left <= right
        }
        (WireObservationValue::F64Bits(left), WireObservationValue::F64Bits(right)) => {
            let left = f64::from_bits(*left);
            let right = f64::from_bits(*right);
            left.is_finite() && right.is_finite() && left <= right
        }
        _ => false,
    }
}

pub(super) fn within_absolute(
    actual: &WireObservationValue,
    expected: &WireObservationValue,
    tolerance: &WireObservationValue,
) -> bool {
    match (actual, expected, tolerance) {
        (
            WireObservationValue::I64(actual),
            WireObservationValue::I64(expected),
            WireObservationValue::I64(tolerance),
        ) => actual.abs_diff(*expected) <= *tolerance as u64,
        (
            WireObservationValue::U64(actual),
            WireObservationValue::U64(expected),
            WireObservationValue::U64(tolerance),
        ) => actual.abs_diff(*expected) <= *tolerance,
        (
            WireObservationValue::F32Bits(actual),
            WireObservationValue::F32Bits(expected),
            WireObservationValue::F32Bits(tolerance),
        ) => {
            let actual = f32::from_bits(*actual);
            let expected = f32::from_bits(*expected);
            let tolerance = f32::from_bits(*tolerance);
            actual.is_finite() && (actual - expected).abs() <= tolerance
        }
        (
            WireObservationValue::F64Bits(actual),
            WireObservationValue::F64Bits(expected),
            WireObservationValue::F64Bits(tolerance),
        ) => {
            let actual = f64::from_bits(*actual);
            let expected = f64::from_bits(*expected);
            let tolerance = f64::from_bits(*tolerance);
            actual.is_finite() && (actual - expected).abs() <= tolerance
        }
        _ => false,
    }
}
