use std::{collections::BTreeMap, fmt::Write};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const LIBTEST_DOMAIN: &[u8] = b"acacia-libtest-passed-inventory-v1\0";
const DOTNET_DOMAIN: &[u8] = b"acacia-dotnet-passed-inventory-v1\0";
const REVIEW_FORMAT: &str = "acacia-passed-inventory-review-v1";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PassedInventoryReview {
    payload: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LibtestReview {
    format: &'static str,
    kind: &'static str,
    suite_digests: Vec<LibtestSuiteDigest>,
    rows: Vec<LibtestRow>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct LibtestSuiteDigest {
    suite: String,
    passed_inventory_sha256: String,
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
    suite_digests: Vec<LibtestSuiteDigest>,
    rows: Vec<LibtestRow>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DotnetReview {
    format: &'static str,
    kind: &'static str,
    passed_inventory_sha256: String,
    rows: Vec<DotnetRow>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DotnetRow {
    method_identity: String,
    display: String,
}

impl PassedInventoryReview {
    pub(super) fn libtest(mut suites: Vec<(String, Vec<String>)>) -> Self {
        for (_, names) in &mut suites {
            names.sort();
        }
        suites.sort();
        let suite_digests = suites
            .iter()
            .map(|(suite, names)| LibtestSuiteDigest {
                suite: suite.clone(),
                passed_inventory_sha256: libtest_passed_digest(names),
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
            suite_digests,
            rows,
        })
    }

    pub(super) fn dotnet(mut rows: Vec<(String, String)>) -> Self {
        rows.sort();
        let passed_inventory_sha256 = dotnet_passed_digest(&rows);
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
            passed_inventory_sha256,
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
        .suite_digests
        .into_iter()
        .map(|digest| (digest.suite, Vec::new()))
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

pub(super) fn valid_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub(super) fn libtest_passed_digest(names: &[String]) -> String {
    let mut sorted = names.to_vec();
    sorted.sort();
    let mut hasher = Sha256::new();
    hasher.update(LIBTEST_DOMAIN);
    for name in sorted {
        update_field(&mut hasher, name.as_bytes());
    }
    finish(hasher)
}

pub(super) fn dotnet_passed_digest(rows: &[(String, String)]) -> String {
    let mut sorted = rows.to_vec();
    sorted.sort();
    let mut hasher = Sha256::new();
    hasher.update(DOTNET_DOMAIN);
    for (identity, display) in sorted {
        update_field(&mut hasher, identity.as_bytes());
        update_field(&mut hasher, display.as_bytes());
    }
    finish(hasher)
}

fn update_field(hasher: &mut Sha256, value: &[u8]) {
    hasher.update((value.len() as u64).to_be_bytes());
    hasher.update(value);
}

fn finish(hasher: Sha256) -> String {
    let mut encoded = String::with_capacity(64);
    for byte in hasher.finalize() {
        write!(&mut encoded, "{byte:02x}").expect("writing to a String cannot fail");
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_digests_are_sorted_framed_and_domain_separated() {
        let first = vec!["beta".to_string(), "alpha".to_string()];
        let second = vec!["alpha".to_string(), "beta".to_string()];
        assert_eq!(
            libtest_passed_digest(&first),
            libtest_passed_digest(&second)
        );
        assert_ne!(
            libtest_passed_digest(&["ab".to_string(), "c".to_string()]),
            libtest_passed_digest(&["a".to_string(), "bc".to_string()])
        );
        assert_ne!(
            libtest_passed_digest(&first),
            dotnet_passed_digest(&[
                ("alpha".to_string(), String::new()),
                ("beta".to_string(), String::new()),
            ])
        );
    }

    #[test]
    fn digest_validation_requires_canonical_lowercase_sha256() {
        assert!(valid_sha256(
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
        ));
        assert!(!valid_sha256(""));
        assert!(!valid_sha256(
            "0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF"
        ));
        assert!(!valid_sha256(
            "g123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
        ));
    }

    #[test]
    fn libtest_review_is_sorted_and_row_substitution_changes_payload_and_digest() {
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
        assert_ne!(first["suiteDigests"], substituted["suiteDigests"]);
        assert_ne!(first["rows"], substituted["rows"]);
    }

    #[test]
    fn dotnet_review_is_sorted_and_row_substitution_changes_payload_and_digest() {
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

        let first: serde_json::Value = serde_json::from_str(first.contents()).unwrap();
        let substituted: serde_json::Value = serde_json::from_str(substituted.contents()).unwrap();
        assert_ne!(
            first["passedInventorySha256"],
            substituted["passedInventorySha256"]
        );
        assert_ne!(first["rows"], substituted["rows"]);
    }
}
