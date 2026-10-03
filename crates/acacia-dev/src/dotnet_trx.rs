use std::collections::{BTreeMap, BTreeSet};

const TEAM_TEST_NAMESPACE: &str = "http://microsoft.com/schemas/VisualStudio/TeamTest/2010";
const STRUCTURAL_ELEMENTS: &[&str] = &[
    "TestRun",
    "TestDefinitions",
    "UnitTest",
    "TestMethod",
    "Results",
    "UnitTestResult",
    "ResultSummary",
    "Counters",
];
const ZERO_COUNTERS: &[&str] = &[
    "failed",
    "error",
    "timeout",
    "aborted",
    "inconclusive",
    "passedButRunAborted",
    "notRunnable",
    "notExecuted",
    "disconnected",
    "warning",
    "completed",
    "inProgress",
    "pending",
];
const USAGE: &str = "usage: acacia-dev dotnet-trx <results.trx>";

pub(crate) struct TrxObservation {
    pub(crate) passed: Vec<(String, String)>,
}

/// Checks the TRX file a `dotnet test` run wrote, which is how a dotnet test
/// step proves that every test it defines ran and passed.
pub(crate) fn check(args: Vec<String>) -> Result<(), String> {
    let [path] = args.as_slice() else {
        return Err(USAGE.to_owned());
    };
    let path = crate::workspace_root()?.join(path);
    let bytes = std::fs::read(&path)
        .map_err(|error| format!("read TRX evidence {}: {error}", path.display()))?;
    let observation = TrxObservation::parse(&bytes)?;
    println!("{}", observation.summary());
    Ok(())
}

impl TrxObservation {
    pub(crate) fn summary(&self) -> String {
        format!(
            "qualified exactly {} passed dotnet tests",
            self.passed.len()
        )
    }

    pub(crate) fn parse(bytes: &[u8]) -> Result<Self, String> {
        let text = std::str::from_utf8(bytes)
            .map_err(|error| format!("TRX evidence is not UTF-8: {error}"))?;
        let document = roxmltree::Document::parse(text)
            .map_err(|error| format!("TRX evidence is malformed XML: {error}"))?;
        let root = document.root_element();
        if root.tag_name().name() != "TestRun" {
            return Err(format!(
                "TRX evidence root was `{}`; expected `TestRun`",
                root.tag_name().name()
            ));
        }
        if root.tag_name().namespace() != Some(TEAM_TEST_NAMESPACE) {
            return Err(format!(
                "TRX TestRun used namespace `{}`; expected `{TEAM_TEST_NAMESPACE}`",
                namespace_label(root)
            ));
        }
        validate_structural_namespaces(root)?;

        let definition_containers = root
            .children()
            .filter(|node| is_team_test_element(*node, "TestDefinitions"))
            .collect::<Vec<_>>();
        let [definition_container] = definition_containers.as_slice() else {
            return Err(format!(
                "TRX TestRun contained {} direct TestDefinitions elements; expected exactly one",
                definition_containers.len()
            ));
        };
        let result_containers = root
            .children()
            .filter(|node| is_team_test_element(*node, "Results"))
            .collect::<Vec<_>>();
        let [result_container] = result_containers.as_slice() else {
            return Err(format!(
                "TRX TestRun contained {} direct Results elements; expected exactly one",
                result_containers.len()
            ));
        };

        let unit_tests = definition_container
            .children()
            .filter(|node| is_team_test_element(*node, "UnitTest"))
            .collect::<Vec<_>>();
        let all_unit_tests = root
            .descendants()
            .filter(|node| is_team_test_element(*node, "UnitTest"))
            .count();
        if unit_tests.len() != all_unit_tests {
            return Err(
                "TRX UnitTest definitions must be direct TestDefinitions children".to_string(),
            );
        }
        let mut definitions = BTreeMap::new();
        for unit_test in unit_tests {
            let id = required_attribute(unit_test, "id")?;
            let methods = unit_test
                .children()
                .filter(|node| is_team_test_element(*node, "TestMethod"))
                .collect::<Vec<_>>();
            let [method] = methods.as_slice() else {
                return Err(format!(
                    "TRX UnitTest `{id}` contained {} TestMethod definitions; expected exactly one",
                    methods.len()
                ));
            };
            let class = required_attribute(*method, "className")?;
            let name = required_attribute(*method, "name")?;
            let identity = format!("{class}.{name}");
            if !valid_method_identity(&identity) {
                return Err(format!(
                    "TRX UnitTest `{id}` has invalid method identity `{identity}`"
                ));
            }
            if definitions.insert(id.to_string(), identity).is_some() {
                return Err(format!("TRX duplicated UnitTest definition id `{id}`"));
            }
        }
        if definitions.is_empty() {
            return Err("TRX evidence contained no UnitTest definitions".to_string());
        }

        let mut passed = Vec::new();
        let mut referenced = BTreeSet::new();
        let mut executions = BTreeSet::new();
        let results = result_container
            .children()
            .filter(|node| is_team_test_element(*node, "UnitTestResult"))
            .collect::<Vec<_>>();
        let all_results = root
            .descendants()
            .filter(|node| is_team_test_element(*node, "UnitTestResult"))
            .count();
        if results.len() != all_results {
            return Err("TRX results must be direct Results children".to_string());
        }
        for result in results {
            let test_id = required_attribute(result, "testId")?;
            let execution_id = required_attribute(result, "executionId")?;
            if !executions.insert((test_id.to_string(), execution_id.to_string())) {
                return Err(format!(
                    "TRX duplicated result testId `{test_id}` executionId `{execution_id}`"
                ));
            }
            let outcome = required_attribute(result, "outcome")?;
            if outcome != "Passed" {
                return Err(format!(
                    "TRX result testId `{test_id}` reported outcome `{outcome}`"
                ));
            }
            let display = required_attribute(result, "testName")?;
            let identity = definitions
                .get(test_id)
                .ok_or_else(|| format!("TRX result references unknown UnitTest id `{test_id}`"))?;
            referenced.insert(test_id.to_string());
            passed.push((identity.clone(), display.to_string()));
        }
        if passed.is_empty() {
            return Err("TRX evidence contained no UnitTestResult records".to_string());
        }
        let defined = definitions.keys().cloned().collect::<BTreeSet<_>>();
        if referenced != defined {
            return Err(format!(
                "TRX result/definition IDs differ: results={referenced:?}, definitions={defined:?}"
            ));
        }
        validate_result_summary(root, passed.len())?;
        Ok(Self { passed })
    }
}

fn valid_method_identity(identity: &str) -> bool {
    !identity.is_empty()
        && identity.contains('.')
        && !identity.contains('(')
        && !identity.chars().any(char::is_whitespace)
}

fn validate_structural_namespaces(root: roxmltree::Node<'_, '_>) -> Result<(), String> {
    for node in root
        .descendants()
        .filter(|node| node.is_element() && STRUCTURAL_ELEMENTS.contains(&node.tag_name().name()))
    {
        if node.tag_name().namespace() != Some(TEAM_TEST_NAMESPACE) {
            return Err(format!(
                "TRX structural element `{}` used namespace `{}`; expected `{TEAM_TEST_NAMESPACE}`",
                node.tag_name().name(),
                namespace_label(node)
            ));
        }
    }
    Ok(())
}

fn namespace_label<'a, 'input>(node: roxmltree::Node<'a, 'input>) -> &'a str {
    match node.tag_name().namespace() {
        Some(namespace) if !namespace.is_empty() => namespace,
        _ => "<none>",
    }
}

fn is_team_test_element(node: roxmltree::Node<'_, '_>, name: &str) -> bool {
    node.is_element()
        && node.tag_name().name() == name
        && node.tag_name().namespace() == Some(TEAM_TEST_NAMESPACE)
}

fn validate_result_summary(
    root: roxmltree::Node<'_, '_>,
    passed_results: usize,
) -> Result<(), String> {
    let summaries = root
        .children()
        .filter(|node| is_team_test_element(*node, "ResultSummary"))
        .collect::<Vec<_>>();
    let [summary] = summaries.as_slice() else {
        return Err(format!(
            "TRX TestRun contained {} direct ResultSummary elements; expected exactly one",
            summaries.len()
        ));
    };
    let all_summaries = root
        .descendants()
        .filter(|node| is_team_test_element(*node, "ResultSummary"))
        .count();
    if all_summaries != 1 {
        return Err("TRX ResultSummary must be a direct TestRun child".to_string());
    }
    let outcome = required_attribute(*summary, "outcome")?;
    if outcome != "Completed" {
        return Err(format!(
            "TRX ResultSummary reported outcome `{outcome}`; expected `Completed`"
        ));
    }

    let counters = summary
        .children()
        .filter(|node| is_team_test_element(*node, "Counters"))
        .collect::<Vec<_>>();
    let [counters] = counters.as_slice() else {
        return Err(format!(
            "TRX ResultSummary contained {} direct Counters elements; expected exactly one",
            counters.len()
        ));
    };
    let all_counters = root
        .descendants()
        .filter(|node| is_team_test_element(*node, "Counters"))
        .count();
    if all_counters != 1 {
        return Err("TRX Counters must be a direct ResultSummary child".to_string());
    }

    for name in ["total", "executed", "passed"] {
        let value = required_counter(*counters, name)?;
        if value != passed_results {
            return Err(format!(
                "TRX Counters `{name}` was {value}; expected {passed_results} parsed passed UnitTestResult records"
            ));
        }
    }
    for name in ZERO_COUNTERS {
        let value = required_counter(*counters, name)?;
        if value != 0 {
            return Err(format!(
                "TRX Counters `{name}` was {value}; expected zero for an all-passed run"
            ));
        }
    }
    Ok(())
}

fn required_attribute<'a, 'input>(
    node: roxmltree::Node<'a, 'input>,
    name: &str,
) -> Result<&'a str, String> {
    node.attribute(name)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            format!(
                "TRX `{}` element omitted non-empty `{name}`",
                node.tag_name().name()
            )
        })
}

fn required_counter(node: roxmltree::Node<'_, '_>, name: &str) -> Result<usize, String> {
    let value = required_attribute(node, name)?;
    if !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!(
            "TRX Counters `{name}` was not an unsigned decimal count: `{value}`"
        ));
    }
    value
        .parse()
        .map_err(|error| format!("TRX Counters `{name}` was outside usize range: {error}"))
}

#[cfg(test)]
#[path = "tests/dotnet_trx/mod.rs"]
mod tests;
