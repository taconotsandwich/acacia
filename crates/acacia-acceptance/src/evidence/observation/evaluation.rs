use super::{
    ObservationContractError, ObservationExpectation, ObservationValue, ObservationValueKind,
};

impl ObservationExpectation {
    pub(super) fn validated_kind(&self) -> Result<ObservationValueKind, ObservationContractError> {
        match self {
            Self::Exact(expected) => Ok(expected.kind()),
            Self::WithinAbsolute {
                expected,
                tolerance,
            } => {
                require_same_numeric_kind(expected, tolerance)?;
                if !is_finite(tolerance) {
                    return Err(ObservationContractError::NonFiniteTolerance);
                }
                if !is_positive(tolerance) {
                    return Err(ObservationContractError::NonPositiveTolerance);
                }
                if !is_finite(expected) {
                    return Err(ObservationContractError::NonFiniteBound);
                }
                Ok(expected.kind())
            }
            Self::AtLeast(minimum) | Self::AtMost(minimum) => {
                require_finite_numeric(minimum)?;
                Ok(minimum.kind())
            }
            Self::BetweenInclusive { minimum, maximum } => {
                require_same_numeric_kind(minimum, maximum)?;
                if !is_finite(minimum) || !is_finite(maximum) {
                    return Err(ObservationContractError::NonFiniteBound);
                }
                if !less_than_or_equal(minimum, maximum) {
                    return Err(ObservationContractError::InvalidInclusiveRange);
                }
                Ok(minimum.kind())
            }
            Self::MatchesObservation(_) => {
                Err(ObservationContractError::RelationalExpectationRequiresDedicatedConstructor)
            }
        }
    }

    pub(super) fn matches(&self, actual: &ObservationValue) -> bool {
        match self {
            Self::Exact(expected) => actual == expected,
            Self::WithinAbsolute {
                expected,
                tolerance,
            } => within_absolute(actual, expected, tolerance),
            Self::AtLeast(minimum) => less_than_or_equal(minimum, actual),
            Self::AtMost(maximum) => less_than_or_equal(actual, maximum),
            Self::BetweenInclusive { minimum, maximum } => {
                less_than_or_equal(minimum, actual) && less_than_or_equal(actual, maximum)
            }
            Self::MatchesObservation(_) => false,
        }
    }
}

fn require_same_numeric_kind(
    left: &ObservationValue,
    right: &ObservationValue,
) -> Result<(), ObservationContractError> {
    if left.kind() != right.kind() {
        return Err(ObservationContractError::MixedValueKinds {
            expected: left.kind(),
            actual: right.kind(),
        });
    }
    require_finite_numeric(left)
}

fn require_finite_numeric(value: &ObservationValue) -> Result<(), ObservationContractError> {
    if !value.kind().is_numeric() {
        return Err(ObservationContractError::NonNumericExpectation(
            value.kind(),
        ));
    }
    if !is_finite(value) {
        return Err(ObservationContractError::NonFiniteBound);
    }
    Ok(())
}

fn is_finite(value: &ObservationValue) -> bool {
    match value {
        ObservationValue::I64(_) | ObservationValue::U64(_) => true,
        ObservationValue::F32Bits(bits) => f32::from_bits(*bits).is_finite(),
        ObservationValue::F64Bits(bits) => f64::from_bits(*bits).is_finite(),
        ObservationValue::Bool(_)
        | ObservationValue::Text(_)
        | ObservationValue::EvidenceDigest(_) => false,
    }
}

fn is_positive(value: &ObservationValue) -> bool {
    match value {
        ObservationValue::I64(value) => *value > 0,
        ObservationValue::U64(value) => *value > 0,
        ObservationValue::F32Bits(bits) => f32::from_bits(*bits) > 0.0,
        ObservationValue::F64Bits(bits) => f64::from_bits(*bits) > 0.0,
        ObservationValue::Bool(_)
        | ObservationValue::Text(_)
        | ObservationValue::EvidenceDigest(_) => false,
    }
}

fn less_than_or_equal(left: &ObservationValue, right: &ObservationValue) -> bool {
    match (left, right) {
        (ObservationValue::I64(left), ObservationValue::I64(right)) => left <= right,
        (ObservationValue::U64(left), ObservationValue::U64(right)) => left <= right,
        (ObservationValue::F32Bits(left), ObservationValue::F32Bits(right)) => {
            let left = f32::from_bits(*left);
            let right = f32::from_bits(*right);
            left.is_finite() && right.is_finite() && left <= right
        }
        (ObservationValue::F64Bits(left), ObservationValue::F64Bits(right)) => {
            let left = f64::from_bits(*left);
            let right = f64::from_bits(*right);
            left.is_finite() && right.is_finite() && left <= right
        }
        _ => false,
    }
}

fn within_absolute(
    actual: &ObservationValue,
    expected: &ObservationValue,
    tolerance: &ObservationValue,
) -> bool {
    match (actual, expected, tolerance) {
        (
            ObservationValue::I64(actual),
            ObservationValue::I64(expected),
            ObservationValue::I64(tolerance),
        ) => actual.abs_diff(*expected) <= *tolerance as u64,
        (
            ObservationValue::U64(actual),
            ObservationValue::U64(expected),
            ObservationValue::U64(tolerance),
        ) => actual.abs_diff(*expected) <= *tolerance,
        (
            ObservationValue::F32Bits(actual),
            ObservationValue::F32Bits(expected),
            ObservationValue::F32Bits(tolerance),
        ) => {
            let actual = f32::from_bits(*actual);
            let expected = f32::from_bits(*expected);
            let tolerance = f32::from_bits(*tolerance);
            actual.is_finite() && (actual - expected).abs() <= tolerance
        }
        (
            ObservationValue::F64Bits(actual),
            ObservationValue::F64Bits(expected),
            ObservationValue::F64Bits(tolerance),
        ) => {
            let actual = f64::from_bits(*actual);
            let expected = f64::from_bits(*expected);
            let tolerance = f64::from_bits(*tolerance);
            actual.is_finite() && (actual - expected).abs() <= tolerance
        }
        _ => false,
    }
}
