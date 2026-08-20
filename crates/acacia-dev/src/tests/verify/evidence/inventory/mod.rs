
use super::*;

#[test]
fn libtest_review_is_sorted_and_row_substitution_changes_payload() {
    let first = PassedInventoryReview::libtest(vec![
        (
            "suite-b".to_string(),
            vec!["test-z".to_string(), "test-a".to_string()],
        ),
        ("suite-a".to_string(), vec!["test-m".to_string()]),
    ]);
    let reordered = PassedInventoryReview::libtest(vec![
        ("suite-a".to_string(), vec!["test-m".to_string()]),
        (
            "suite-b".to_string(),
            vec!["test-a".to_string(), "test-z".to_string()],
        ),
    ]);
    assert_eq!(first, reordered);
    let substituted = PassedInventoryReview::libtest(vec![
        ("suite-a".to_string(), vec!["test-m".to_string()]),
        (
            "suite-b".to_string(),
            vec!["test-a".to_string(), "test-y".to_string()],
        ),
    ]);
    assert_ne!(first, substituted);

    let first: serde_json::Value = serde_json::from_str(first.contents()).unwrap();
    let substituted: serde_json::Value = serde_json::from_str(substituted.contents()).unwrap();
    assert_ne!(first["rows"], substituted["rows"]);
}

#[test]
fn dotnet_review_is_sorted_and_row_substitution_changes_payload() {
    let first = PassedInventoryReview::dotnet(vec![
        (
            "Type.Method".to_string(),
            "Type.Method(value: 2)".to_string(),
        ),
        (
            "Type.Method".to_string(),
            "Type.Method(value: 1)".to_string(),
        ),
    ]);
    let reordered = PassedInventoryReview::dotnet(vec![
        (
            "Type.Method".to_string(),
            "Type.Method(value: 1)".to_string(),
        ),
        (
            "Type.Method".to_string(),
            "Type.Method(value: 2)".to_string(),
        ),
    ]);
    assert_eq!(first, reordered);
    let substituted = PassedInventoryReview::dotnet(vec![
        (
            "Type.Method".to_string(),
            "Type.Method(value: 1)".to_string(),
        ),
        ("Type.Other".to_string(), "Type.Other(value: 2)".to_string()),
    ]);
    assert_ne!(first, substituted);
    assert_eq!(
        parse_dotnet_review(first.contents()).unwrap(),
        vec![
            "Type.Method(value: 1)".to_string(),
            "Type.Method(value: 2)".to_string(),
        ]
    );

    let first: serde_json::Value = serde_json::from_str(first.contents()).unwrap();
    let substituted: serde_json::Value = serde_json::from_str(substituted.contents()).unwrap();
    assert_ne!(first["rows"], substituted["rows"]);
}

#[test]
fn two_passed_cases_that_render_the_same_display_name_record_as_one_name() {
    let display = "Type.Theory(value: a long value···)";
    let review = PassedInventoryReview::dotnet(vec![
        ("Type.Theory".to_string(), display.to_string()),
        ("Type.Theory".to_string(), display.to_string()),
    ]);

    assert_eq!(
        parse_dotnet_review(review.contents()).unwrap(),
        vec![display.to_string()]
    );
    let document: serde_json::Value = serde_json::from_str(review.contents()).unwrap();
    assert_eq!(document["rows"].as_array().unwrap().len(), 2);
}
