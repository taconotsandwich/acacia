use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct SnapshotTolerance {
    pub absolute: f64,
    pub relative: f64,
}

impl SnapshotTolerance {
    pub fn validate(self) -> Result<(), String> {
        if [self.absolute, self.relative]
            .iter()
            .all(|value| value.is_finite() && *value >= 0.0)
        {
            Ok(())
        } else {
            Err("snapshot tolerances must be finite and nonnegative".into())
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
) -> Result<Vec<SnapshotDifference>, String> {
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
            let allowed = tolerance
                .absolute
                .max(tolerance.relative * left.abs().max(right.abs()));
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

fn difference(
    expected: &Value,
    actual: &Value,
    path: &str,
    differences: &mut Vec<SnapshotDifference>,
) {
    differences.push(SnapshotDifference {
        path: path.into(),
        expected: Some(expected.clone()),
        actual: Some(actual.clone()),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn selected_state_preserves_integer_precision_array_order_and_missing_fields() {
        let expected = json!({"id":9007199254740993_u64,"items":[1,2],"a/b":true});
        let actual = json!({"id":9007199254740992_u64,"items":[2,1]});
        let differences = compare_snapshot(
            &expected,
            &actual,
            SnapshotTolerance {
                absolute: 10.0,
                relative: 0.0,
            },
        )
        .unwrap();
        assert_eq!(
            differences
                .iter()
                .map(|difference| difference.path.as_str())
                .collect::<Vec<_>>(),
            ["/a~1b", "/id", "/items/0", "/items/1"]
        );
    }

    #[test]
    fn floating_tolerance_is_explicit_and_invalid_tolerance_is_rejected() {
        let expected = json!({"position": [1.0, 200.0]});
        let actual = json!({"position": [1.0001, 200.1]});
        assert_eq!(
            compare_snapshot(&expected, &actual, SnapshotTolerance::default())
                .unwrap()
                .len(),
            2
        );
        assert!(compare_snapshot(
            &expected,
            &actual,
            SnapshotTolerance {
                absolute: 0.001,
                relative: 0.001
            }
        )
        .unwrap()
        .is_empty());
        assert!(compare_snapshot(
            &expected,
            &actual,
            SnapshotTolerance {
                absolute: f64::NAN,
                relative: 0.0
            }
        )
        .is_err());
    }
}
