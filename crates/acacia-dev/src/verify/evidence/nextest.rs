use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use roxmltree::Node;
use serde::Deserialize;

use super::{EvidenceArtifact, LibtestTarget};
use crate::cargo_target::{current_host_triple, host_test_deps, CargoTestTarget};

pub(crate) const INVENTORY: &str = "nextest-inventory.json";
pub(crate) const JUNIT: &str = "nextest-junit.xml";

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Inventory {
    rust_build_meta: serde_json::Value,
    test_count: usize,
    rust_suites: BTreeMap<String, Suite>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Suite {
    package_name: String,
    binary_id: String,
    binary_name: String,
    binary_path: String,
    kind: String,
    status: String,
    testcases: BTreeMap<String, Test>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Test {
    kind: String,
    ignored: bool,
    filter_match: FilterMatch,
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
enum FilterMatch {
    Matches,
    Mismatch { reason: String },
}

pub(super) fn qualify(
    target: &LibtestTarget,
    process_success: bool,
    artifacts: &[EvidenceArtifact<'_>],
) -> Result<String, String> {
    if !process_success {
        return Err(
            "nextest process failed; successful evidence cannot override its status".into(),
        );
    }
    let inventory: Inventory = serde_json::from_slice(artifact(artifacts, INVENTORY)?)
        .map_err(|error| format!("invalid nextest inventory: {error}"))?;
    validate_inventory(&inventory, target)?;
    let xml = std::str::from_utf8(artifact(artifacts, JUNIT)?)
        .map_err(|error| format!("nextest JUnit is not UTF-8: {error}"))?;
    let document = roxmltree::Document::parse(xml)
        .map_err(|error| format!("invalid nextest JUnit: {error}"))?;
    let root = document.root_element();
    if !root.has_tag_name("testsuites") {
        return Err("nextest JUnit root must be testsuites".into());
    }
    let mut seen = BTreeSet::new();
    let mut total = 0;
    let mut skipped = 0;
    for node in root.children().filter(Node::is_element) {
        if !node.has_tag_name("testsuite") {
            return Err("unexpected element in nextest JUnit root".into());
        }
        let id = attribute(node, "name")?;
        if !seen.insert(id) {
            return Err(format!("duplicate nextest JUnit suite {id}"));
        }
        let suite = inventory
            .rust_suites
            .get(id)
            .ok_or_else(|| format!("nextest JUnit contains an unlisted binary {id}"))?;
        let suite_skipped = qualify_suite(node, suite)?;
        total += suite.testcases.len();
        skipped += suite_skipped;
    }
    for (id, suite) in &inventory.rust_suites {
        if !suite.testcases.is_empty() && !seen.contains(id.as_str()) {
            return Err(format!("nextest JUnit omitted listed binary {id}"));
        }
    }
    counts(root, total, skipped)?;
    if total != inventory.test_count || total == skipped {
        return Err("nextest must execute tests and account for the complete inventory".into());
    }
    Ok(format!(
        "qualified {} executed tests across {} nextest binaries; {skipped} skipped",
        total - skipped,
        inventory.rust_suites.len()
    ))
}

fn artifact<'a>(artifacts: &'a [EvidenceArtifact<'_>], name: &str) -> Result<&'a [u8], String> {
    let matching = artifacts
        .iter()
        .filter(|artifact| artifact.path == name)
        .collect::<Vec<_>>();
    match matching.as_slice() {
        [artifact] => Ok(artifact.bytes),
        _ => Err(format!("nextest evidence requires exactly one {name}")),
    }
}

fn validate_inventory(inventory: &Inventory, target: &LibtestTarget) -> Result<(), String> {
    let host = inventory
        .rust_build_meta
        .pointer("/platforms/host/platform/triple")
        .and_then(serde_json::Value::as_str);
    if host.is_none() || host != current_host_triple() {
        return Err("nextest inventory host does not match the verifier host".into());
    }
    let host_deps = inventory
        .rust_build_meta
        .get("target-directory")
        .and_then(serde_json::Value::as_str)
        .map(|target_directory| host_test_deps(Path::new(target_directory)))
        .ok_or("nextest inventory omitted its target directory")?;
    let mut seen = BTreeSet::new();
    let mut total = 0;
    for (id, suite) in &inventory.rust_suites {
        if id != &suite.binary_id || suite.status != "listed" {
            return Err(format!("nextest binary {id} was not completely listed"));
        }
        if Path::new(&suite.binary_path).parent() != Some(host_deps.as_path()) {
            return Err(format!(
                "nextest binary {id} was not built for the host in {}",
                host_deps.display()
            ));
        }
        let requirement = target
            .required_suites
            .iter()
            .find(|required| {
                required.package == suite.package_name
                    && match required.target {
                        CargoTestTarget::Lib => {
                            suite.kind == "lib"
                                && suite.binary_name
                                    == required
                                        .lib_runner
                                        .map(str::to_owned)
                                        .unwrap_or_else(|| required.package.replace('-', "_"))
                        }
                        CargoTestTarget::Bin(name) => {
                            suite.kind == "bin" && suite.binary_name == name
                        }
                        CargoTestTarget::IntegrationTest(name) => {
                            suite.kind == "test" && suite.binary_name == name
                        }
                        CargoTestTarget::Default | CargoTestTarget::DocTests(_) => false,
                    }
            })
            .ok_or_else(|| format!("nextest listed an unexpected binary {id}"))?;
        if !requirement.applies_to_current_host() || !seen.insert(requirement.descriptor()) {
            return Err(format!(
                "nextest binary {id} has a duplicate or inapplicable requirement"
            ));
        }
        for (name, test) in &suite.testcases {
            let filter = target.selection.filter.is_none_or(|filter| {
                if target.selection.exact {
                    name == filter
                } else {
                    name.contains(filter)
                }
            });
            let ignored = if target.selection.ignored_only {
                test.ignored
            } else {
                target.selection.include_ignored || !test.ignored
            };
            let selected = match &test.filter_match {
                FilterMatch::Matches => true,
                FilterMatch::Mismatch { reason }
                    if matches!(reason.as_str(), "ignored" | "string") =>
                {
                    false
                }
                FilterMatch::Mismatch { reason } => {
                    return Err(format!(
                        "nextest used an unmodeled filter for {id}::{name}: {reason}"
                    ))
                }
            };
            if test.kind != "test" || selected != (filter && ignored) {
                return Err(format!(
                    "nextest selection disagrees with the evidence policy for {id}::{name}"
                ));
            }
        }
        total += suite.testcases.len();
    }
    if seen.len() != target.required_suites.len() || total != inventory.test_count {
        return Err(
            "nextest inventory omitted a required suite or has inconsistent test counts".into(),
        );
    }
    Ok(())
}

fn qualify_suite(node: Node<'_, '_>, suite: &Suite) -> Result<usize, String> {
    let mut seen = BTreeSet::new();
    let mut skipped = 0;
    for case in node.children().filter(Node::is_element) {
        if matches!(
            case.tag_name().name(),
            "system-out" | "system-err" | "properties"
        ) {
            continue;
        }
        if !case.has_tag_name("testcase") {
            return Err("unexpected nextest JUnit suite element".into());
        }
        let name = attribute(case, "name")?;
        if attribute(case, "classname")? != suite.binary_id || !seen.insert(name) {
            return Err(format!(
                "nextest JUnit has a duplicate or misidentified test {name}"
            ));
        }
        let test = suite
            .testcases
            .get(name)
            .ok_or_else(|| format!("nextest ran an unlisted test {name}"))?;
        let mut skip_count = 0;
        for result in case.children().filter(Node::is_element) {
            match result.tag_name().name() {
                "system-out" | "system-err" => {}
                "skipped" => skip_count += 1,
                other => {
                    return Err(format!(
                        "nextest test {name} reported {other}; failures and retries do not qualify"
                    ))
                }
            }
        }
        let expected_skip = usize::from(matches!(test.filter_match, FilterMatch::Mismatch { .. }));
        if skip_count != expected_skip {
            return Err(format!("nextest unexpectedly skipped or executed {name}"));
        }
        skipped += skip_count;
    }
    if seen.len() != suite.testcases.len() {
        return Err(format!(
            "nextest JUnit omitted tests from {}",
            suite.binary_id
        ));
    }
    counts(node, seen.len(), skipped)?;
    Ok(skipped)
}

fn attribute<'a>(node: Node<'a, '_>, name: &str) -> Result<&'a str, String> {
    node.attribute(name)
        .ok_or_else(|| format!("nextest JUnit is missing {name}"))
}

fn counts(node: Node<'_, '_>, tests: usize, skipped: usize) -> Result<(), String> {
    for (name, expected) in [
        ("tests", tests),
        ("skipped", skipped),
        ("failures", 0),
        ("errors", 0),
    ] {
        if attribute(node, name)?.parse::<usize>().ok() != Some(expected) {
            return Err(format!(
                "nextest JUnit {name} count does not match its test records"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/verify/evidence/nextest.rs"]
mod tests;
