use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

use serde::{Deserialize, Serialize};

const REVIEW_FORMAT: &str = "acacia-passed-inventory-review-v1";
const DRIFT_NAMES_SHOWN: usize = 20;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PassedInventoryReview {
    payload: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LibtestReview {
    format: &'static str,
    kind: &'static str,
    suites: Vec<LibtestSuiteDeclaration>,
    rows: Vec<LibtestRow>,
}

/// Names a suite the run covered, so a suite that passed nothing still appears.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct LibtestSuiteDeclaration {
    suite: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct LibtestRow {
    suite: String,
    passed_name: String,
}

/// The review as it is read back, which cannot reuse `LibtestReview` because
/// that one pins its format tags to static strings.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LibtestReviewDocument {
    format: String,
    kind: String,
    suites: Vec<LibtestSuiteDeclaration>,
    rows: Vec<LibtestRow>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DotnetReview {
    format: &'static str,
    kind: &'static str,
    rows: Vec<DotnetRow>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct DotnetRow {
    method_identity: String,
    display: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DotnetReviewDocument {
    format: String,
    kind: String,
    rows: Vec<DotnetRow>,
}

impl PassedInventoryReview {
    pub(super) fn libtest(mut suites: Vec<(String, Vec<String>)>) -> Self {
        for (_, names) in &mut suites {
            names.sort();
        }
        suites.sort();
        let declarations = suites
            .iter()
            .map(|(suite, _)| LibtestSuiteDeclaration {
                suite: suite.clone(),
            })
            .collect();
        let rows = suites
            .into_iter()
            .flat_map(|(suite, names)| {
                names.into_iter().map(move |passed_name| LibtestRow {
                    suite: suite.clone(),
                    passed_name,
                })
            })
            .collect();
        Self::serialize(&LibtestReview {
            format: REVIEW_FORMAT,
            kind: "libtest",
            suites: declarations,
            rows,
        })
    }

    pub(super) fn dotnet(mut rows: Vec<(String, String)>) -> Self {
        rows.sort();
        let rows = rows
            .into_iter()
            .map(|(method_identity, display)| DotnetRow {
                method_identity,
                display,
            })
            .collect();
        Self::serialize(&DotnetReview {
            format: REVIEW_FORMAT,
            kind: "dotnet",
            rows,
        })
    }

    fn serialize(document: &impl Serialize) -> Self {
        let mut payload = serde_json::to_string_pretty(document)
            .expect("review payload serialization cannot fail");
        payload.push('\n');
        Self { payload }
    }

    pub(crate) fn contents(&self) -> &str {
        &self.payload
    }
}

/// Reads back the review a completed run wrote beside its logs, so the recorder
/// pins the artifact a human can inspect rather than parsing the same output a
/// second time by its own rules.
///
/// Suites with nothing passing are carried through as empty, because a suite
/// that stops running is exactly what the inventory has to notice.
pub(crate) fn parse_libtest_review(payload: &str) -> Result<BTreeMap<String, Vec<String>>, String> {
    let document = serde_json::from_str::<LibtestReviewDocument>(payload)
        .map_err(|error| format!("passed-inventory review is unreadable: {error}"))?;
    if document.format != REVIEW_FORMAT || document.kind != "libtest" {
        return Err(format!(
            "passed-inventory review declares `{}` kind `{}`; expected `{REVIEW_FORMAT}` kind `libtest`",
            document.format, document.kind
        ));
    }
    let mut suites = document
        .suites
        .into_iter()
        .map(|declaration| (declaration.suite, Vec::new()))
        .collect::<BTreeMap<_, Vec<String>>>();
    for row in document.rows {
        let Some(names) = suites.get_mut(&row.suite) else {
            return Err(format!(
                "passed-inventory review lists test `{}` under undeclared suite `{}`",
                row.passed_name, row.suite
            ));
        };
        names.push(row.passed_name);
    }
    Ok(suites)
}

pub(crate) fn parse_dotnet_review(payload: &str) -> Result<Vec<String>, String> {
    let document = serde_json::from_str::<DotnetReviewDocument>(payload)
        .map_err(|error| format!("passed-inventory review is unreadable: {error}"))?;
    if document.format != REVIEW_FORMAT || document.kind != "dotnet" {
        return Err(format!(
            "passed-inventory review declares `{}` kind `{}`; expected `{REVIEW_FORMAT}` kind `dotnet`",
            document.format, document.kind
        ));
    }
    let mut names = document
        .rows
        .into_iter()
        .map(|row| row.display)
        .collect::<Vec<_>>();
    names.sort();
    // xUnit truncates long theory display names, so two cases can render identically;
    // the sorted-set inventory cannot hold both.
    names.dedup();
    Ok(names)
}

/// Names what moved rather than leaving the operator with only a count.
///
/// Removals lead, because a test that stopped running is the failure this
/// mechanism exists to catch, and additions are usually its explanation.
pub(super) fn inventory_drift(
    descriptor: &str,
    expected: &BTreeSet<&str>,
    observed: &BTreeSet<&str>,
) -> String {
    let mut message = format!(
        "{descriptor} passed {} tests; its recorded inventory has {}",
        observed.len(),
        expected.len()
    );
    for (label, names) in [
        ("no longer passing", expected.difference(observed)),
        ("not in the inventory", observed.difference(expected)),
    ] {
        let names = names.copied().collect::<Vec<_>>();
        if names.is_empty() {
            continue;
        }
        let shown = names.len().min(DRIFT_NAMES_SHOWN);
        write!(
            &mut message,
            "\n  {} ({}): {}",
            label,
            names.len(),
            names[..shown].join(", ")
        )
        .expect("writing to a String cannot fail");
        if names.len() > shown {
            write!(&mut message, ", and {} more", names.len() - shown)
                .expect("writing to a String cannot fail");
        }
    }
    message.push_str("\n  re-run the step with `--record` if the change is intended");
    message
}

#[cfg(test)]
mod tests {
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
}
