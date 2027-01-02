use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, thiserror::Error)]
pub enum SnapshotToleranceError {
    #[error("snapshot tolerances must be finite and nonnegative")]
    InvalidTolerance { absolute: f64, relative: f64 },
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct SnapshotTolerance {
    pub absolute: f64,
    pub relative: f64,
}

impl SnapshotTolerance {
    /// Replaces [`Self::absolute`].
    pub fn with_absolute(mut self, absolute: f64) -> Self {
        self.absolute = absolute;
        self
    }

    /// Replaces [`Self::relative`].
    pub fn with_relative(mut self, relative: f64) -> Self {
        self.relative = relative;
        self
    }
}

impl SnapshotTolerance {
    pub(crate) fn validate(self) -> Result<(), SnapshotToleranceError> {
        if [self.absolute, self.relative]
            .iter()
            .all(|value| value.is_finite() && *value >= 0.0)
        {
            Ok(())
        } else {
            Err(SnapshotToleranceError::InvalidTolerance {
                absolute: self.absolute,
                relative: self.relative,
            })
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SnapshotDifference {
    pub path: String,
    pub expected: Option<Value>,
    pub actual: Option<Value>,
}

/// Compare the fields selected by the author. Arrays retain order, integers
/// retain exact precision, and only floating-point values use tolerances.
pub fn compare_snapshot(
    expected: &Value,
    actual: &Value,
    tolerance: SnapshotTolerance,
) -> Result<Vec<SnapshotDifference>, SnapshotToleranceError> {
    tolerance.validate()?;
    let mut differences = Vec::new();
    compare(expected, actual, "", tolerance, &mut differences);
    Ok(differences)
}

fn compare(
    expected: &Value,
    actual: &Value,
    path: &str,
    tolerance: SnapshotTolerance,
    differences: &mut Vec<SnapshotDifference>,
) {
    if expected == actual || differences.len() >= 32 {
        return;
    }
    match (expected, actual) {
        (Value::Object(left), Value::Object(right)) => {
            let keys: std::collections::BTreeSet<_> = left.keys().chain(right.keys()).collect();
            for key in keys {
                let path = format!("{path}/{}", key.replace('~', "~0").replace('/', "~1"));
                compare_entry(left.get(key), right.get(key), &path, tolerance, differences);
            }
        }
        (Value::Array(left), Value::Array(right)) => {
            for index in 0..left.len().max(right.len()) {
                compare_entry(
                    left.get(index),
                    right.get(index),
                    &format!("{path}/{index}"),
                    tolerance,
                    differences,
                );
                if differences.len() >= 32 {
                    break;
                }
            }
        }
        (Value::Number(left), Value::Number(right)) if left.is_f64() && right.is_f64() => {
            let left = left.as_f64().expect("finite JSON number");
            let right = right.as_f64().expect("finite JSON number");
            let allowed = tolerance.absolute.max(tolerance.relative * left.abs().max(right.abs()));
            if (left - right).abs() > allowed {
                difference(expected, actual, path, differences);
            }
        }
        _ => difference(expected, actual, path, differences),
    }
}

fn compare_entry(
    expected: Option<&Value>,
    actual: Option<&Value>,
    path: &str,
    tolerance: SnapshotTolerance,
    differences: &mut Vec<SnapshotDifference>,
) {
    if differences.len() >= 32 {
        return;
    }
    match (expected, actual) {
        (Some(expected), Some(actual)) => compare(expected, actual, path, tolerance, differences),
        _ => differences.push(SnapshotDifference {
            path: path.into(),
            expected: expected.cloned(),
            actual: actual.cloned(),
        }),
    }
}

fn difference(expected: &Value, actual: &Value, path: &str, differences: &mut Vec<SnapshotDifference>) {
    differences.push(SnapshotDifference {
        path: path.into(),
        expected: Some(expected.clone()),
        actual: Some(actual.clone()),
    });
}

#[cfg(test)]
#[path = "tests/snapshot/mod.rs"]
mod tests;
