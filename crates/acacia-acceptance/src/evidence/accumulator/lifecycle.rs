use std::collections::BTreeSet;

use crate::{
    HarnessContractCode, ScenarioExecutionId, ScenarioFailure, evidence::AutomatedRunFailure,
};

pub(super) fn fixture_selection_failure(
    count: usize,
    fixture_selection_step_expected: bool,
) -> Option<ScenarioFailure> {
    let (code, diagnostic) = match (fixture_selection_step_expected, count) {
        (true, 1) | (false, 0) => return None,
        (true, 0) => (
            "fixture.selection.missing",
            "scenario did not start its reviewed fixture-selection step".to_owned(),
        ),
        (true, count) => (
            "fixture.selection.duplicate",
            format!("scenario started {count} fixture-selection steps; expected exactly one"),
        ),
        (false, count) => (
            "fixture.selection.unexpected",
            format!(
                "scenario started {count} fixture-selection steps but its reviewed feature does \
                 not declare one"
            ),
        ),
    };
    Some(harness_failure(code, diagnostic).expect("fixed fixture-selection failure is valid"))
}

pub(super) fn harness_failure(
    code: &str,
    diagnostic: impl Into<String>,
) -> Result<ScenarioFailure, String> {
    let code = HarnessContractCode::parse(code).map_err(|error| error.to_string())?;
    ScenarioFailure::harness_contract(code, diagnostic).map_err(|error| error.to_string())
}

pub(super) fn record_run_failure(
    failures: &mut Vec<AutomatedRunFailure>,
    code: &str,
    diagnostic: impl Into<String>,
) {
    let diagnostic = diagnostic.into();
    let failure = AutomatedRunFailure::new(code, diagnostic.trim().to_owned())
        .expect("fixed automated run failure code and diagnostic are valid");
    if !failures.contains(&failure) {
        failures.push(failure);
    }
}

pub(super) fn inventory_mismatch(
    label: &str,
    expected: &BTreeSet<ScenarioExecutionId>,
    actual: &BTreeSet<ScenarioExecutionId>,
) -> String {
    let missing = expected
        .difference(actual)
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    let unexpected = actual
        .difference(expected)
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    format!(
        "{label} does not match exact reviewed inventory; missing={missing:?}, \
         unexpected={unexpected:?}"
    )
}
