//! Stable Cargo test identities, nextest filterset construction, and JSON
//! parsers for `cargo nextest list --message-format json` and
//! `cargo nextest run --message-format libtest-json-plus`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use acacia_test::{FailureKind, SourceLocation, TestDescriptor, TestFailure, TestLanguage, TestOptions};
use serde::Deserialize;

const CARGO_ID_PREFIX: &str = "cargo:";

/// Format a stable Cargo test identity from project-relative manifest path,
/// nextest `binary-id`, and Rust test case name.
pub fn format_cargo_test_id(manifest_rel: &str, binary_id: &str, case_name: &str) -> String {
    let manifest = manifest_rel.replace('\\', "/");
    format!("{CARGO_ID_PREFIX}{manifest}#{binary_id}#{case_name}")
}

/// Parse a stable Cargo test identity into `(manifest, binary_id, case_name)`.
pub fn parse_cargo_test_id(id: &str) -> Option<(&str, &str, &str)> {
    let rest = id.strip_prefix(CARGO_ID_PREFIX)?;
    let (manifest, rest) = rest.split_once('#')?;
    let (binary_id, case_name) = rest.split_once('#')?;
    if manifest.is_empty() || binary_id.is_empty() || case_name.is_empty() {
        return None;
    }
    Some((manifest, binary_id, case_name))
}

/// Whether `id` identifies a Cargo test case discovered via `cargo-nextest`.
pub fn is_cargo_test_id(id: &str) -> bool {
    parse_cargo_test_id(id).is_some()
}

/// One discovered Cargo `#[test]` case along with the metadata nextest needs to
/// execute it by exact id and correlate its `libtest-json-plus` stream events.
#[derive(Clone, Debug, PartialEq)]
pub struct CargoTestCase {
    pub descriptor: TestDescriptor,
    pub manifest_rel: String,
    pub manifest_abs: PathBuf,
    pub workspace_root: PathBuf,
    pub package_name: String,
    pub binary_id: String,
    pub binary_name: String,
    pub case_name: String,
    pub default_features: bool,
    pub features: Vec<String>,
}

impl CargoTestCase {
    /// Exact `"name"` string nextest emits in `libtest-json-plus` test events.
    pub fn libtest_name(&self) -> String {
        format!("{}::{}${}", self.package_name, self.binary_name, self.case_name)
    }
}

#[derive(Deserialize)]
struct NextestListOutput {
    #[serde(rename = "rust-suites", default)]
    rust_suites: BTreeMap<String, NextestSuite>,
}

#[derive(Deserialize)]
struct NextestSuite {
    #[serde(rename = "package-name")]
    package_name: String,
    #[serde(rename = "binary-id")]
    binary_id: String,
    #[serde(rename = "binary-name")]
    binary_name: String,
    status: String,
    #[serde(default)]
    testcases: BTreeMap<String, NextestTestCase>,
}

#[derive(Deserialize)]
struct NextestTestCase {
    #[serde(default)]
    ignored: bool,
    #[serde(rename = "filter-match")]
    filter_match: NextestFilterMatch,
}

#[derive(Deserialize)]
struct NextestFilterMatch {
    status: String,
}

/// Parse `cargo-nextest nextest list --message-format json` stdout into
/// deterministic, non-ignored [`CargoTestCase`] entries.
pub fn parse_nextest_list_json(
    stdout: &[u8],
    manifest_rel: &str,
    manifest_abs: &Path,
    workspace_root: &Path,
    default_features: bool,
    features: &[String],
) -> Result<Vec<CargoTestCase>, TestFailure> {
    let parsed: NextestListOutput = serde_json::from_slice(stdout).map_err(|error| {
        TestFailure::new(
            FailureKind::Infrastructure,
            format!("failed to parse cargo-nextest list JSON for {manifest_rel}: {error}"),
        )
    })?;
    let manifest_rel = manifest_rel.replace('\\', "/");
    let mut cases = Vec::new();
    for suite in parsed.rust_suites.into_values() {
        if suite.status != "listed" {
            continue;
        }
        for (case_name, case) in suite.testcases {
            if case.ignored || case.filter_match.status != "matches" {
                continue;
            }
            let id = format_cargo_test_id(&manifest_rel, &suite.binary_id, &case_name);
            let descriptor = TestDescriptor {
                id,
                name: case_name.clone(),
                language: TestLanguage::Rust,
                source: SourceLocation {
                    file: manifest_rel.clone(),
                    line: 0,
                },
                options: TestOptions::default(),
                covers: Vec::new(),
                parameters: Vec::new(),
            };
            descriptor
                .validate()
                .map_err(|error| TestFailure::new(FailureKind::Setup, error.to_string()))?;
            cases.push(CargoTestCase {
                descriptor,
                manifest_rel: manifest_rel.clone(),
                manifest_abs: manifest_abs.to_path_buf(),
                workspace_root: workspace_root.to_path_buf(),
                package_name: suite.package_name.clone(),
                binary_id: suite.binary_id.clone(),
                binary_name: suite.binary_name.clone(),
                case_name,
                default_features,
                features: features.to_vec(),
            });
        }
    }
    cases.sort_by(|left, right| left.descriptor.id.cmp(&right.descriptor.id));
    Ok(cases)
}

/// Build a nextest `-E` filterset matching exactly the given `(binary_id, case)`
/// pairs.
pub fn build_exact_filter_expression(cases: &[(&str, &str)]) -> String {
    cases
        .iter()
        .map(|(binary_id, case_name)| {
            format!(
                "(binary_id(={}) & test(={}))",
                escape_filterset_literal(binary_id),
                escape_filterset_literal(case_name)
            )
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

fn escape_filterset_literal(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        if matches!(character, '\\' | ')' | '(' | '~' | '/' | ' ' | '\t' | '\n' | '\r') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

/// Terminal outcome reported by nextest for one Cargo test case.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CargoCaseOutcome {
    Passed,
    Failed,
    Ignored,
    TimedOut,
}

/// One test-level event parsed from nextest's `libtest-json-plus` stream.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NextestRunEvent {
    TestStarted {
        name: String,
    },
    TestFinished {
        name: String,
        outcome: CargoCaseOutcome,
        elapsed_ms: u64,
        stdout: Option<String>,
    },
}

#[derive(Deserialize)]
struct RawLibtestEvent {
    #[serde(rename = "type")]
    kind: String,
    event: String,
    name: Option<String>,
    exec_time: Option<f64>,
    stdout: Option<String>,
}

/// Parse newline-delimited `libtest-json-plus` events emitted on stdout by
/// `cargo-nextest nextest run --message-format libtest-json-plus`.
pub fn parse_libtest_json_stream(stdout: &[u8]) -> Result<Vec<NextestRunEvent>, TestFailure> {
    let text = String::from_utf8_lossy(stdout);
    let mut events = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || !trimmed.starts_with('{') {
            continue;
        }
        let raw: RawLibtestEvent = serde_json::from_str(trimmed).map_err(|error| {
            TestFailure::new(
                FailureKind::Infrastructure,
                format!("failed to parse cargo-nextest libtest-json-plus line: {error}"),
            )
        })?;
        if raw.kind != "test" {
            continue;
        }
        let Some(name) = raw.name else {
            continue;
        };
        match raw.event.as_str() {
            "started" => events.push(NextestRunEvent::TestStarted { name }),
            "ok" => events.push(NextestRunEvent::TestFinished {
                name,
                outcome: CargoCaseOutcome::Passed,
                elapsed_ms: seconds_to_millis(raw.exec_time),
                stdout: raw.stdout,
            }),
            "failed" => events.push(NextestRunEvent::TestFinished {
                name,
                outcome: CargoCaseOutcome::Failed,
                elapsed_ms: seconds_to_millis(raw.exec_time),
                stdout: raw.stdout,
            }),
            "ignored" => events.push(NextestRunEvent::TestFinished {
                name,
                outcome: CargoCaseOutcome::Ignored,
                elapsed_ms: seconds_to_millis(raw.exec_time),
                stdout: raw.stdout,
            }),
            "timeout" => events.push(NextestRunEvent::TestFinished {
                name,
                outcome: CargoCaseOutcome::TimedOut,
                elapsed_ms: seconds_to_millis(raw.exec_time),
                stdout: raw.stdout,
            }),
            _ => {}
        }
    }
    Ok(events)
}

fn seconds_to_millis(seconds: Option<f64>) -> u64 {
    seconds
        .filter(|value| value.is_finite() && *value >= 0.0)
        .map(|value| (value * 1000.0).round() as u64)
        .unwrap_or(0)
}
