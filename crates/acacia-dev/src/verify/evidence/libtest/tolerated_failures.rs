use std::collections::{BTreeMap, BTreeSet};

use super::{error::LibtestError, TestStatus};
use crate::verify::evidence::StepId;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct ToleratedFailure {
    step: StepId,
    suite: &'static str,
    test: &'static str,
}

const TOLERATED_FAILURES: &[ToleratedFailure] = &[];

#[cfg(test)]
impl ToleratedFailure {
    pub(super) const fn new(step: StepId, suite: &'static str, test: &'static str) -> Self {
        Self { step, suite, test }
    }
}

pub(super) const fn production_ledger() -> &'static [ToleratedFailure] {
    TOLERATED_FAILURES
}

#[derive(Clone, Copy)]
pub(super) struct ObservedTest<'a> {
    suite: &'a str,
    test: &'a str,
    status: TestStatus,
}

impl<'a> ObservedTest<'a> {
    pub(super) const fn new(suite: &'a str, test: &'a str, status: TestStatus) -> Self {
        Self {
            suite,
            test,
            status,
        }
    }
}

#[cfg(test)]
pub(super) fn reconcile<'a>(
    step: StepId,
    observed: impl IntoIterator<Item = ObservedTest<'a>>,
) -> Result<usize, LibtestError> {
    reconcile_with(step, TOLERATED_FAILURES, observed)
}

pub(super) fn reconcile_with<'a>(
    step: StepId,
    ledger: &[ToleratedFailure],
    observed: impl IntoIterator<Item = ObservedTest<'a>>,
) -> Result<usize, LibtestError> {
    validate_ledger(ledger)?;
    let mut observed_by_name = BTreeMap::new();
    for observation in observed {
        let key = (observation.suite, observation.test);
        if observed_by_name.insert(key, observation.status).is_some() {
            return Err(LibtestError::malformed(format!(
                "duplicate observed tolerated-failure identity `{}::{}`",
                observation.suite, observation.test
            )));
        }
    }

    let configured = ledger
        .iter()
        .filter(|entry| entry.step == step)
        .map(|entry| (entry.suite, entry.test))
        .collect::<BTreeSet<_>>();
    let mut tolerated = 0usize;
    for entry in ledger.iter().filter(|entry| entry.step == step) {
        match observed_by_name.get(&(entry.suite, entry.test)) {
            Some(TestStatus::Failed) => {
                tolerated = tolerated.checked_add(1).ok_or_else(|| {
                    LibtestError::malformed("tolerated libtest failure count overflowed usize")
                })?;
            }
            Some(TestStatus::Passed) => {
                return Err(LibtestError::policy_mismatch(format!(
                    "tolerated libtest failure for step `{}` is stale: `{}::{}` passed",
                    step.as_str(),
                    entry.suite,
                    entry.test
                )));
            }
            Some(TestStatus::Ignored) => {
                return Err(LibtestError::policy_mismatch(format!(
                    "tolerated libtest failure for step `{}` is stale: `{}::{}` was ignored instead of failing",
                    step.as_str(),
                    entry.suite,
                    entry.test
                )));
            }
            None => {
                return Err(LibtestError::policy_mismatch(format!(
                    "tolerated libtest failure for step `{}` was not discovered: `{}::{}`",
                    step.as_str(),
                    entry.suite,
                    entry.test
                )));
            }
        }
    }

    for ((suite, test), status) in observed_by_name {
        if status == TestStatus::Failed && !configured.contains(&(suite, test)) {
            return Err(LibtestError::red(format!(
                "libtest test failed without tolerance for step `{}`: `{suite}::{test}`",
                step.as_str()
            )));
        }
    }
    Ok(tolerated)
}

pub(super) fn is_listed(
    ledger: &[ToleratedFailure],
    step: StepId,
    suite: &str,
    test: &str,
) -> bool {
    ledger
        .iter()
        .any(|entry| entry.step == step && entry.suite == suite && entry.test == test)
}

fn validate_ledger(ledger: &[ToleratedFailure]) -> Result<(), LibtestError> {
    let mut previous = None;
    for entry in ledger {
        if !entry.step.is_valid() || entry.suite.is_empty() || entry.test.is_empty() {
            return Err(LibtestError::policy_mismatch(format!(
                "invalid tolerated libtest failure row: {entry:?}"
            )));
        }
        if previous.is_some_and(|prior| prior >= entry) {
            return Err(LibtestError::policy_mismatch(
                "tolerated libtest failures must be strictly sorted and unique",
            ));
        }
        previous = Some(entry);
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../tests/verify/evidence/libtest/tolerated_failures/mod.rs"]
mod tests;
