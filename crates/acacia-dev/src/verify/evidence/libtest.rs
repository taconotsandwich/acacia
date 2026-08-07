use std::collections::{BTreeMap, BTreeSet};

pub(crate) mod error;
mod qualification;
mod tolerated_failures;

use error::LibtestError;
use qualification::{parse_suite_identities, require_passed_statuses};
use tolerated_failures::{
    is_listed, production_ledger, reconcile_with, ObservedTest, ToleratedFailure,
};

use super::inventory::{libtest_passed_digest, PassedInventoryReview};
use super::{LibtestSuite, LibtestTarget, StepId};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TestStatus {
    Passed,
    Failed,
    Ignored,
}

#[derive(Default)]
struct LibtestObservation {
    suites: Vec<SuiteObservation>,
}

#[derive(Default)]
struct SuiteObservation {
    announced: usize,
    passed: usize,
    failed: usize,
    ignored: usize,
    filtered: usize,
    summary_ok: bool,
    tests: BTreeMap<String, TestStatus>,
    pending_test: Option<String>,
}

impl SuiteObservation {
    fn new(announced: usize) -> Self {
        Self {
            announced,
            ..Self::default()
        }
    }

    fn record(&mut self, status: TestStatus) -> Result<(), LibtestError> {
        let field = match status {
            TestStatus::Passed => &mut self.passed,
            TestStatus::Failed => &mut self.failed,
            TestStatus::Ignored => &mut self.ignored,
        };
        *field = field.checked_add(1).ok_or_else(|| {
            LibtestError::malformed("malformed libtest output: status count overflowed usize")
        })?;
        Ok(())
    }

    fn record_named(&mut self, name: &str, status: TestStatus) -> Result<(), LibtestError> {
        if self.tests.insert(name.to_string(), status).is_some() {
            return Err(LibtestError::malformed(format!(
                "malformed libtest output: duplicate test name `{name}` within one suite"
            )));
        }
        self.record(status)
    }

    fn finish_pending(&mut self, status: TestStatus) -> Result<(), LibtestError> {
        let name = self.pending_test.take().ok_or_else(|| {
            LibtestError::malformed(
                "malformed libtest output: standalone status has no pending test",
            )
        })?;
        self.record_named(&name, status)
    }

    fn emitted(&self) -> Result<usize, LibtestError> {
        checked_sum(
            [self.passed, self.failed, self.ignored],
            "emitted test status count",
        )
    }

    fn executed(&self) -> Result<usize, LibtestError> {
        checked_sum([self.passed, self.failed], "executed test count")
    }
}

pub(super) fn qualify_libtest(
    step_id: StepId,
    target: &LibtestTarget,
    process_success: bool,
    stdout: Option<&str>,
    stderr: Option<&str>,
) -> Result<String, LibtestError> {
    qualify_libtest_with_ledger(
        step_id,
        target,
        process_success,
        stdout,
        stderr,
        production_ledger(),
    )
}

fn qualify_libtest_with_ledger(
    step_id: StepId,
    target: &LibtestTarget,
    process_success: bool,
    stdout: Option<&str>,
    stderr: Option<&str>,
    ledger: &[ToleratedFailure],
) -> Result<String, LibtestError> {
    let (observation, identities) = observe_libtest(target, stdout, stderr)?;
    let tolerated = qualify_required_suites(
        step_id,
        &observation,
        &identities,
        &target.required_suites,
        target.selection.filter.is_none() && !target.selection.ignored_only,
        ledger,
    )?;
    let executed = observation.executed()?;
    let expected_executed = target.current_expected_executed().ok_or_else(|| {
        LibtestError::policy_mismatch(
            "libtest-target has no exact expectation for the current desktop host",
        )
    })?;
    if executed != expected_executed {
        return Err(LibtestError::policy_mismatch(format!(
            "libtest executed {} tests; expected exactly {}",
            executed, expected_executed
        )));
    }
    require_success_or_tolerance(step_id, process_success, tolerated)?;
    let tolerated_detail = match tolerated {
        0 => String::new(),
        1 => "; 1 tolerated failure".to_string(),
        count => format!("; {count} tolerated failures"),
    };
    Ok(format!(
        "qualified {} executed tests across {} libtest suite{}{}",
        executed,
        observation.suites.len(),
        if observation.suites.len() == 1 {
            ""
        } else {
            "s"
        },
        tolerated_detail
    ))
}

pub(super) fn review_libtest(
    step_id: StepId,
    target: &LibtestTarget,
    process_success: bool,
    stdout: Option<&str>,
    stderr: Option<&str>,
) -> Result<PassedInventoryReview, LibtestError> {
    let (observation, identities) = observe_libtest(target, stdout, stderr)?;
    let tolerated = reconcile_with(
        step_id,
        production_ledger(),
        observed_tests(&observation, &identities),
    )?;
    validate_failed_summaries(&observation)?;
    require_success_or_tolerance(step_id, process_success, tolerated)?;
    let suites = identities
        .into_iter()
        .zip(observation.suites)
        .map(|(identity, suite)| {
            let passed = suite
                .tests
                .into_iter()
                .filter_map(|(name, status)| (status == TestStatus::Passed).then_some(name))
                .collect();
            (identity, passed)
        })
        .collect();
    Ok(PassedInventoryReview::libtest(suites))
}

fn observe_libtest(
    target: &LibtestTarget,
    stdout: Option<&str>,
    stderr: Option<&str>,
) -> Result<(LibtestObservation, Vec<String>), LibtestError> {
    let stdout = stdout.ok_or_else(|| {
        LibtestError::malformed("evidence policy requires captured stdout and stderr logs")
    })?;
    let stderr = stderr.ok_or_else(|| {
        LibtestError::malformed("evidence policy requires captured stdout and stderr logs")
    })?;
    let observation = LibtestObservation::parse(stdout)?;
    let identities = parse_suite_identities(stderr, &target.required_suites)?;
    if identities.len() != observation.suites.len() {
        return Err(LibtestError::malformed(format!(
            "cargo announced {} test targets but libtest emitted {} suites",
            identities.len(),
            observation.suites.len()
        )));
    }
    Ok((observation, identities))
}

fn qualify_required_suites(
    step_id: StepId,
    observation: &LibtestObservation,
    identities: &[String],
    requirements: &[LibtestSuite],
    broad_selection: bool,
    ledger: &[ToleratedFailure],
) -> Result<usize, LibtestError> {
    let expected = requirements
        .iter()
        .map(LibtestSuite::descriptor)
        .collect::<BTreeSet<_>>();
    let observed = identities.iter().cloned().collect::<BTreeSet<_>>();
    if expected != observed || identities.len() != observed.len() {
        return Err(LibtestError::policy_mismatch(format!(
            "cargo test target identity mismatch: expected {expected:?}, observed {observed:?}"
        )));
    }
    let tolerance = reconcile_with(step_id, ledger, observed_tests(observation, identities));
    for requirement in requirements {
        let outcome = requirement.current_outcome().ok_or_else(|| {
            LibtestError::policy_mismatch(
                "libtest suite has no exact expectation for the current desktop host",
            )
        })?;
        let descriptor = requirement.descriptor();
        let index = identities
            .iter()
            .position(|identity| identity == &descriptor)
            .ok_or_else(|| {
                LibtestError::policy_mismatch(format!(
                    "required cargo test target `{descriptor}` was not executed"
                ))
            })?;
        let suite = &observation.suites[index];
        let executed = suite.executed()?;
        if executed != outcome.expected_executed {
            return Err(LibtestError::policy_mismatch(format!(
                "cargo test target `{descriptor}` executed {executed} tests; expected exactly {}",
                outcome.expected_executed
            )));
        }
        for required in &outcome.required_tests {
            let statuses = suite
                .tests
                .get(*required)
                .copied()
                .into_iter()
                .collect::<Vec<_>>();
            let is_tolerated_failure = statuses == [TestStatus::Failed]
                && is_listed(ledger, step_id, &descriptor, required);
            let defer_unlisted_failure = statuses == [TestStatus::Failed] && tolerance.is_err();
            if !is_tolerated_failure && !defer_unlisted_failure {
                require_passed_statuses(
                    required,
                    &statuses,
                    suite.tests.keys().map(String::as_str),
                )?;
            }
        }
        if tolerance.is_ok() {
            let passed_names = suite
                .tests
                .iter()
                .filter_map(|(name, status)| {
                    (*status == TestStatus::Passed).then_some(name.to_string())
                })
                .collect::<Vec<_>>();
            if outcome.required_tests.len() == outcome.expected_executed {
                let expected_passed = outcome
                    .required_tests
                    .iter()
                    .copied()
                    .filter(|required| suite.tests.get(*required) == Some(&TestStatus::Passed))
                    .collect::<BTreeSet<_>>();
                let observed_passed = passed_names
                    .iter()
                    .map(String::as_str)
                    .collect::<BTreeSet<_>>();
                if observed_passed != expected_passed {
                    return Err(LibtestError::policy_mismatch(format!(
                        "cargo test target `{descriptor}` passed names {observed_passed:?}; expected exactly {expected_passed:?}"
                    )));
                }
            }
            let actual_digest = libtest_passed_digest(&passed_names);
            match outcome.passed_inventory_digest {
                Some(expected_digest)
                    if expected_digest == super::PENDING_PASSED_INVENTORY_DIGEST =>
                {
                    return Err(LibtestError::policy_mismatch(format!(
                        "cargo test target `{descriptor}` still has a pending passed-inventory SHA-256; actual `{actual_digest}`"
                    )))
                }
                Some(expected_digest) if actual_digest != expected_digest => {
                    return Err(LibtestError::policy_mismatch(format!(
                        "cargo test target `{descriptor}` passed-inventory SHA-256 was `{actual_digest}`; expected `{expected_digest}`"
                    )))
                }
                None if outcome.required_tests.len() != outcome.expected_executed => {
                    return Err(LibtestError::policy_mismatch(format!(
                        "cargo test target `{descriptor}` omitted the required passed-inventory SHA-256; actual `{actual_digest}`"
                    )))
                }
                _ => {}
            }
        }
        let ignored = suite
            .tests
            .iter()
            .filter_map(|(name, status)| (*status == TestStatus::Ignored).then_some(name.as_str()))
            .collect::<BTreeSet<_>>();
        let expected_ignored = outcome
            .expected_ignored
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        if ignored != expected_ignored {
            return Err(LibtestError::policy_mismatch(format!(
                "cargo test target `{descriptor}` ignored tests {ignored:?}; expected exactly {expected_ignored:?}"
            )));
        }
        let expected_filtered = outcome.expected_skipped.len();
        if broad_selection && suite.filtered != expected_filtered {
            return Err(LibtestError::policy_mismatch(format!(
                "cargo test target `{descriptor}` filtered out {} tests; expected exactly {expected_filtered} declared skips",
                suite.filtered
            )));
        }
        if !broad_selection && suite.filtered < expected_filtered {
            return Err(LibtestError::policy_mismatch(format!(
                "cargo test target `{descriptor}` filtered out {} tests; expected at least {expected_filtered} declared skips",
                suite.filtered
            )));
        }
    }
    let tolerated = tolerance?;
    validate_failed_summaries(observation)?;
    Ok(tolerated)
}

fn observed_tests<'a>(
    observation: &'a LibtestObservation,
    identities: &'a [String],
) -> impl Iterator<Item = ObservedTest<'a>> {
    identities
        .iter()
        .zip(&observation.suites)
        .flat_map(|(suite, observation)| {
            observation
                .tests
                .iter()
                .map(move |(test, status)| ObservedTest::new(suite, test, *status))
        })
}

fn validate_failed_summaries(observation: &LibtestObservation) -> Result<(), LibtestError> {
    if let Some(suite) = observation
        .suites
        .iter()
        .find(|suite| !suite.summary_ok && suite.failed == 0)
    {
        return Err(LibtestError::red(format!(
            "libtest summary was not successful despite reporting {} failed tests",
            suite.failed
        )));
    }
    Ok(())
}

fn require_success_or_tolerance(
    step_id: StepId,
    process_success: bool,
    tolerated: usize,
) -> Result<(), LibtestError> {
    if process_success || tolerated > 0 {
        return Ok(());
    }
    Err(LibtestError::red(format!(
        "libtest process for step `{}` failed without a tolerated test failure",
        step_id.as_str()
    )))
}

impl LibtestObservation {
    fn parse(output: &str) -> Result<Self, LibtestError> {
        let mut observation = Self::default();
        let mut suite: Option<SuiteObservation> = None;
        for line in output.lines().map(str::trim) {
            if suite
                .as_ref()
                .is_some_and(|active| active.pending_test.is_some())
            {
                if let Some(status) = parse_standalone_test_status(line) {
                    suite
                        .as_mut()
                        .expect("pending test requires an active suite")
                        .finish_pending(status)?;
                }
                continue;
            }
            if let Some(count) = parse_running_count(line)? {
                if suite.replace(SuiteObservation::new(count)).is_some() {
                    return Err(LibtestError::malformed(
                        "malformed libtest output: suite started before prior summary",
                    ));
                }
                continue;
            }
            if line.starts_with("test result:") {
                let observed = suite.take().ok_or_else(|| {
                    LibtestError::malformed(
                        "malformed libtest output: result summary has no running count",
                    )
                })?;
                let summary = parse_summary(line)?;
                validate_suite(&observed, &summary)?;
                observation.suites.push(SuiteObservation {
                    filtered: summary.filtered,
                    summary_ok: summary.ok,
                    ..observed
                });
                continue;
            }
            if line.starts_with("test ") && line.contains(" ... ") {
                let (name, status) = parse_test_status(line)?;
                let active = suite.as_mut().ok_or_else(|| {
                    LibtestError::malformed(format!(
                        "malformed libtest output: test status outside a suite: {line}"
                    ))
                })?;
                if let Some(status) = status {
                    active.record_named(name, status)?;
                } else {
                    active.pending_test = Some(name.to_string());
                }
            }
        }
        if suite.is_some() {
            return Err(LibtestError::malformed(
                "malformed libtest output: running count has no result summary",
            ));
        }
        if observation.suites.is_empty() {
            return Err(LibtestError::malformed(
                "libtest output contained no test result summary",
            ));
        }
        Ok(observation)
    }

    fn executed(&self) -> Result<usize, LibtestError> {
        self.suites.iter().try_fold(0usize, |total, suite| {
            total.checked_add(suite.executed()?).ok_or_else(|| {
                LibtestError::malformed(
                    "malformed libtest output: executed test count overflowed usize",
                )
            })
        })
    }
}

fn validate_suite(
    observed: &SuiteObservation,
    summary: &LibtestSummary,
) -> Result<(), LibtestError> {
    if summary.measured != 0 {
        return Err(LibtestError::malformed(format!(
            "malformed libtest output: measured tests are unsupported, found {}",
            summary.measured
        )));
    }
    let summarized = checked_sum(
        [
            summary.passed,
            summary.failed,
            summary.ignored,
            summary.measured,
        ],
        "summary test count",
    )?;
    if summarized != observed.announced {
        return Err(LibtestError::malformed(format!(
            "malformed libtest output: announced {} tests but summary accounted for {summarized}",
            observed.announced
        )));
    }
    let emitted = observed.emitted()?;
    if emitted != observed.announced {
        return Err(LibtestError::malformed(format!(
            "malformed libtest output: announced {} tests but emitted {emitted} test status lines",
            observed.announced
        )));
    }
    for (label, emitted, summarized) in [
        ("passed", observed.passed, summary.passed),
        ("failed", observed.failed, summary.failed),
        ("ignored", observed.ignored, summary.ignored),
    ] {
        if emitted != summarized {
            return Err(LibtestError::malformed(format!(
                "malformed libtest output: emitted {emitted} {label} statuses but summary reported {summarized}"
            )));
        }
    }
    Ok(())
}

fn checked_sum<const N: usize>(values: [usize; N], label: &str) -> Result<usize, LibtestError> {
    values.into_iter().try_fold(0usize, |total, value| {
        total.checked_add(value).ok_or_else(|| {
            LibtestError::malformed(format!(
                "malformed libtest output: {label} overflowed usize"
            ))
        })
    })
}

fn parse_running_count(line: &str) -> Result<Option<usize>, LibtestError> {
    let Some(rest) = line.strip_prefix("running ") else {
        return Ok(None);
    };
    let Some(number) = rest
        .strip_suffix(" tests")
        .or_else(|| rest.strip_suffix(" test"))
    else {
        return Err(LibtestError::malformed(format!(
            "malformed libtest running count: {line}"
        )));
    };
    number.parse().map(Some).map_err(|error| {
        LibtestError::malformed(format!(
            "malformed libtest running count `{number}`: {error}"
        ))
    })
}

fn parse_test_status(line: &str) -> Result<(&str, Option<TestStatus>), LibtestError> {
    let body = line
        .strip_prefix("test ")
        .ok_or_else(|| LibtestError::malformed(format!("malformed libtest status: {line}")))?;
    let (name, status) = body
        .rsplit_once(" ... ")
        .ok_or_else(|| LibtestError::malformed(format!("malformed libtest status: {line}")))?;
    if name.is_empty() {
        return Err(LibtestError::malformed(format!(
            "malformed libtest status with empty name: {line}"
        )));
    }
    Ok((name, parse_inline_test_status(status)))
}

fn parse_inline_test_status(status: &str) -> Option<TestStatus> {
    match status {
        "ok" => Some(TestStatus::Passed),
        "FAILED" => Some(TestStatus::Failed),
        "ignored" => Some(TestStatus::Ignored),
        status if status.starts_with("ignored,") => Some(TestStatus::Ignored),
        _ => None,
    }
}

fn parse_standalone_test_status(line: &str) -> Option<TestStatus> {
    parse_inline_test_status(line)
}

struct LibtestSummary {
    ok: bool,
    passed: usize,
    failed: usize,
    ignored: usize,
    measured: usize,
    filtered: usize,
}

fn parse_summary(line: &str) -> Result<LibtestSummary, LibtestError> {
    let body = line
        .strip_prefix("test result: ")
        .ok_or_else(|| LibtestError::malformed(format!("malformed libtest summary: {line}")))?;
    let (status, counts) = body
        .split_once(". ")
        .ok_or_else(|| LibtestError::malformed(format!("malformed libtest summary: {line}")))?;
    if !matches!(status, "ok" | "FAILED") {
        return Err(LibtestError::malformed(format!(
            "malformed libtest summary status `{status}`"
        )));
    }
    let mut fields = BTreeMap::new();
    for field in counts.split(';').map(str::trim) {
        let Some((number, label)) = field.split_once(' ') else {
            continue;
        };
        if matches!(
            label,
            "passed" | "failed" | "ignored" | "measured" | "filtered out"
        ) {
            let count = number.parse::<usize>().map_err(|error| {
                LibtestError::malformed(format!(
                    "malformed libtest summary count `{number}`: {error}"
                ))
            })?;
            if fields.insert(label, count).is_some() {
                return Err(LibtestError::malformed(format!(
                    "malformed libtest summary duplicated `{label}`: {line}"
                )));
            }
        }
    }
    let required = |label| {
        fields.get(label).copied().ok_or_else(|| {
            LibtestError::malformed(format!(
                "malformed libtest summary missing `{label}`: {line}"
            ))
        })
    };
    Ok(LibtestSummary {
        ok: status == "ok",
        passed: required("passed")?,
        failed: required("failed")?,
        ignored: required("ignored")?,
        measured: required("measured")?,
        filtered: required("filtered out")?,
    })
}
