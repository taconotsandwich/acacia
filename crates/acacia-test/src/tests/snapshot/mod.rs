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
    assert!(
        compare_snapshot(
            &expected,
            &actual,
            SnapshotTolerance {
                absolute: 0.001,
                relative: 0.001
            }
        )
        .unwrap()
        .is_empty()
    );
    assert!(matches!(
        compare_snapshot(
            &expected,
            &actual,
            SnapshotTolerance {
                absolute: f64::NAN,
                relative: 0.0
            }
        ),
        Err(SnapshotToleranceError::InvalidTolerance { .. })
    ));
}
