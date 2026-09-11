use std::fmt::Debug;

use crate::TestFailure;

pub struct Expect;

impl Expect {
    #[track_caller]
    pub fn is_true(actual: bool) -> Result<(), TestFailure> {
        Self::equal(true, actual)
    }

    #[track_caller]
    pub fn is_false(actual: bool) -> Result<(), TestFailure> {
        Self::equal(false, actual)
    }

    #[track_caller]
    pub fn equal<T: PartialEq + Debug>(expected: T, actual: T) -> Result<(), TestFailure> {
        if expected == actual {
            Ok(())
        } else {
            Err(difference("values are not equal", expected, actual))
        }
    }

    #[track_caller]
    pub fn not_equal<T: PartialEq + Debug>(unexpected: T, actual: T) -> Result<(), TestFailure> {
        if unexpected != actual {
            Ok(())
        } else {
            Err(difference("values unexpectedly match", unexpected, actual))
        }
    }

    #[track_caller]
    pub fn near(expected: f64, actual: f64, tolerance: f64) -> Result<(), TestFailure> {
        if !tolerance.is_finite() || tolerance < 0.0 {
            return Err(TestFailure::assertion(
                "tolerance must be finite and nonnegative",
            ));
        }
        if expected.is_finite() && actual.is_finite() && (expected - actual).abs() <= tolerance {
            Ok(())
        } else {
            Err(difference(
                format!("values differ by more than {tolerance}"),
                expected,
                actual,
            ))
        }
    }

    #[track_caller]
    pub fn sequence_equal<T: PartialEq + Debug>(
        expected: &[T],
        actual: &[T],
    ) -> Result<(), TestFailure> {
        Self::equal(expected, actual)
    }

    #[track_caller]
    pub fn error_is<T, E: PartialEq + Debug>(
        actual: Result<T, E>,
        expected: E,
    ) -> Result<(), TestFailure> {
        match actual {
            Ok(_) => Err(TestFailure::assertion(format!(
                "expected error {expected:?}, got success"
            ))),
            Err(actual) => Self::equal(expected, actual),
        }
    }
}

#[track_caller]
fn difference(message: impl Into<String>, expected: impl Debug, actual: impl Debug) -> TestFailure {
    let mut failure = TestFailure::assertion(message);
    failure.expected = Some(Box::new(serde_json::Value::String(format!("{expected:?}"))));
    failure.actual = Some(Box::new(serde_json::Value::String(format!("{actual:?}"))));
    failure
}
