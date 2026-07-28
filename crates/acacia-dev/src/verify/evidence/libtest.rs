use std::collections::{BTreeMap, BTreeSet};

use super::inventory::{libtest_passed_digest, PassedInventoryReview};
use super::{LibtestSuite, LibtestTarget};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TestStatus {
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

    fn record(&mut self, status: TestStatus) -> Result<(), String> {
        let field = match status {
            TestStatus::Passed => &mut self.passed,
            TestStatus::Failed => &mut self.failed,
            TestStatus::Ignored => &mut self.ignored,
        };
        *field = field
            .checked_add(1)
            .ok_or_else(|| "malformed libtest output: status count overflowed usize".to_string())?;
        Ok(())
    }

    fn record_named(&mut self, name: &str, status: TestStatus) -> Result<(), String> {
        if self.tests.insert(name.to_string(), status).is_some() {
            return Err(format!(
                "malformed libtest output: duplicate test name `{name}` within one suite"
            ));
        }
        self.record(status)
    }

    fn finish_pending(&mut self, status: TestStatus) -> Result<(), String> {
        let name = self.pending_test.take().ok_or_else(|| {
            "malformed libtest output: standalone status has no pending test".to_string()
        })?;
        self.record_named(&name, status)
    }

    fn emitted(&self) -> Result<usize, String> {
        checked_sum(
            [self.passed, self.failed, self.ignored],
            "emitted test status count",
        )
    }

    fn executed(&self) -> Result<usize, String> {
        checked_sum([self.passed, self.failed], "executed test count")
    }
}

pub(super) fn qualify_libtest(
    target: &LibtestTarget,
    stdout: Option<&str>,
    stderr: Option<&str>,
) -> Result<String, String> {
    let (observation, identities) = observe_libtest(target, stdout, stderr)?;
    qualify_required_suites(
        &observation,
        &identities,
        &target.required_suites,
        target.selection.filter.is_none() && !target.selection.ignored_only,
    )?;
    let executed = observation.executed()?;
    let expected_executed = target.current_expected_executed().ok_or_else(|| {
        "libtest-target has no exact expectation for the current desktop host".to_string()
    })?;
    if executed != expected_executed {
        return Err(format!(
            "libtest executed {} tests; expected exactly {}",
            executed, expected_executed
        ));
    }
    Ok(format!(
        "qualified {} executed tests across {} libtest suite{}",
        executed,
        observation.suites.len(),
        if observation.suites.len() == 1 {
            ""
        } else {
            "s"
        }
    ))
}

pub(super) fn review_libtest(
    target: &LibtestTarget,
    stdout: Option<&str>,
    stderr: Option<&str>,
) -> Result<PassedInventoryReview, String> {
    let (observation, identities) = observe_libtest(target, stdout, stderr)?;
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
) -> Result<(LibtestObservation, Vec<String>), String> {
    let stdout = stdout
        .ok_or_else(|| "evidence policy requires captured stdout and stderr logs".to_string())?;
    let stderr = stderr
        .ok_or_else(|| "evidence policy requires captured stdout and stderr logs".to_string())?;
    let observation = LibtestObservation::parse(stdout)?;
    let identities = parse_suite_identities(stderr, &target.required_suites)?;
    if identities.len() != observation.suites.len() {
        return Err(format!(
            "cargo announced {} test targets but libtest emitted {} suites",
            identities.len(),
            observation.suites.len()
        ));
    }
    Ok((observation, identities))
}

fn qualify_required_suites(
    observation: &LibtestObservation,
    identities: &[String],
    requirements: &[LibtestSuite],
    broad_selection: bool,
) -> Result<(), String> {
    let expected = requirements
        .iter()
        .map(LibtestSuite::descriptor)
        .collect::<BTreeSet<_>>();
    let observed = identities.iter().cloned().collect::<BTreeSet<_>>();
    if expected != observed || identities.len() != observed.len() {
        return Err(format!(
            "cargo test target identity mismatch: expected {expected:?}, observed {observed:?}"
        ));
    }
    for requirement in requirements {
        let outcome = requirement.current_outcome().ok_or_else(|| {
            "libtest suite has no exact expectation for the current desktop host".to_string()
        })?;
        let descriptor = requirement.descriptor();
        let index = identities
            .iter()
            .position(|identity| identity == &descriptor)
            .ok_or_else(|| format!("required cargo test target `{descriptor}` was not executed"))?;
        let suite = &observation.suites[index];
        let executed = suite.executed()?;
        if executed != outcome.expected_executed {
            return Err(format!(
                "cargo test target `{descriptor}` executed {executed} tests; expected exactly {}",
                outcome.expected_executed
            ));
        }
        for required in &outcome.required_tests {
            let statuses = suite
                .tests
                .get(*required)
                .copied()
                .into_iter()
                .collect::<Vec<_>>();
            require_passed_statuses(required, &statuses)?;
        }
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
                .collect::<BTreeSet<_>>();
            let observed_passed = passed_names
                .iter()
                .map(String::as_str)
                .collect::<BTreeSet<_>>();
            if observed_passed != expected_passed {
                return Err(format!(
                    "cargo test target `{descriptor}` passed names {observed_passed:?}; expected exactly {expected_passed:?}"
                ));
            }
        }
        let actual_digest = libtest_passed_digest(&passed_names);
        match outcome.passed_inventory_digest {
            Some(expected_digest)
                if expected_digest == super::PENDING_PASSED_INVENTORY_DIGEST =>
            {
                return Err(format!(
                    "cargo test target `{descriptor}` still has a pending passed-inventory SHA-256; actual `{actual_digest}`"
                ))
            }
            Some(expected_digest) if actual_digest != expected_digest => {
                return Err(format!(
                    "cargo test target `{descriptor}` passed-inventory SHA-256 was `{actual_digest}`; expected `{expected_digest}`"
                ))
            }
            None if outcome.required_tests.len() != outcome.expected_executed => {
                return Err(format!(
                    "cargo test target `{descriptor}` omitted the required passed-inventory SHA-256; actual `{actual_digest}`"
                ))
            }
            _ => {}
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
            return Err(format!(
                "cargo test target `{descriptor}` ignored tests {ignored:?}; expected exactly {expected_ignored:?}"
            ));
        }
        let expected_filtered = outcome.expected_skipped.len();
        if broad_selection && suite.filtered != expected_filtered {
            return Err(format!(
                "cargo test target `{descriptor}` filtered out {} tests; expected exactly {expected_filtered} declared skips",
                suite.filtered
            ));
        }
        if !broad_selection && suite.filtered < expected_filtered {
            return Err(format!(
                "cargo test target `{descriptor}` filtered out {} tests; expected at least {expected_filtered} declared skips",
                suite.filtered
            ));
        }
    }
    Ok(())
}

fn require_passed_statuses(required: &str, statuses: &[TestStatus]) -> Result<(), String> {
    match statuses {
        [] => Err(format!("required libtest `{required}` was not discovered")),
        statuses if statuses.contains(&TestStatus::Failed) => {
            Err(format!("required libtest `{required}` failed"))
        }
        statuses if statuses.contains(&TestStatus::Ignored) => {
            Err(format!("required libtest `{required}` was ignored"))
        }
        _ => Ok(()),
    }
}

impl LibtestObservation {
    fn parse(output: &str) -> Result<Self, String> {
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
                    return Err(
                        "malformed libtest output: suite started before prior summary".to_string(),
                    );
                }
                continue;
            }
            if line.starts_with("test result:") {
                let observed = suite.take().ok_or_else(|| {
                    "malformed libtest output: result summary has no running count".to_string()
                })?;
                let summary = parse_summary(line)?;
                validate_suite(&observed, &summary)?;
                if !summary.ok || summary.failed > 0 {
                    return Err(format!("libtest summary was not successful: {line}"));
                }
                observation.suites.push(SuiteObservation {
                    filtered: summary.filtered,
                    ..observed
                });
                continue;
            }
            if line.starts_with("test ") && line.contains(" ... ") {
                let (name, status) = parse_test_status(line)?;
                let active = suite.as_mut().ok_or_else(|| {
                    format!("malformed libtest output: test status outside a suite: {line}")
                })?;
                if let Some(status) = status {
                    active.record_named(name, status)?;
                } else {
                    active.pending_test = Some(name.to_string());
                }
            }
        }
        if suite.is_some() {
            return Err(
                "malformed libtest output: running count has no result summary".to_string(),
            );
        }
        if observation.suites.is_empty() {
            return Err("libtest output contained no test result summary".to_string());
        }
        Ok(observation)
    }

    fn executed(&self) -> Result<usize, String> {
        self.suites.iter().try_fold(0usize, |total, suite| {
            total.checked_add(suite.executed()?).ok_or_else(|| {
                "malformed libtest output: executed test count overflowed usize".to_string()
            })
        })
    }
}

fn validate_suite(observed: &SuiteObservation, summary: &LibtestSummary) -> Result<(), String> {
    if summary.measured != 0 {
        return Err(format!(
            "malformed libtest output: measured tests are unsupported, found {}",
            summary.measured
        ));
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
        return Err(format!(
            "malformed libtest output: announced {} tests but summary accounted for {summarized}",
            observed.announced
        ));
    }
    let emitted = observed.emitted()?;
    if emitted != observed.announced {
        return Err(format!(
            "malformed libtest output: announced {} tests but emitted {emitted} test status lines",
            observed.announced
        ));
    }
    for (label, emitted, summarized) in [
        ("passed", observed.passed, summary.passed),
        ("failed", observed.failed, summary.failed),
        ("ignored", observed.ignored, summary.ignored),
    ] {
        if emitted != summarized {
            return Err(format!(
                "malformed libtest output: emitted {emitted} {label} statuses but summary reported {summarized}"
            ));
        }
    }
    Ok(())
}

fn checked_sum<const N: usize>(values: [usize; N], label: &str) -> Result<usize, String> {
    values.into_iter().try_fold(0usize, |total, value| {
        total
            .checked_add(value)
            .ok_or_else(|| format!("malformed libtest output: {label} overflowed usize"))
    })
}

struct RawSuiteIdentity {
    target: String,
    runner: String,
}

fn parse_suite_identities(
    stderr: &str,
    requirements: &[LibtestSuite],
) -> Result<Vec<String>, String> {
    let mut identities = Vec::new();
    for line in stderr.lines().map(str::trim) {
        let raw = if let Some(body) = line.strip_prefix("Running ") {
            let (descriptor, executable) = body
                .rsplit_once(" (")
                .ok_or_else(|| format!("malformed cargo test target announcement: {line}"))?;
            let executable = executable.strip_suffix(')').ok_or_else(|| {
                format!("malformed cargo test target executable announcement: {line}")
            })?;
            Some(RawSuiteIdentity {
                target: parse_running_target(descriptor)?,
                runner: runner_target_name(executable)?,
            })
        } else {
            line.strip_prefix("Doc-tests ")
                .map(|name| RawSuiteIdentity {
                    target: format!("doc-tests:{name}"),
                    runner: name.to_string(),
                })
        };
        if let Some(raw) = raw {
            let identity = resolve_suite_identity(&raw, requirements)?;
            if identities.contains(&identity) {
                return Err(format!(
                    "cargo announced test target `{identity}` more than once"
                ));
            }
            identities.push(identity);
        }
    }
    Ok(identities)
}

fn parse_running_target(descriptor: &str) -> Result<String, String> {
    let normalized = descriptor.replace('\\', "/");
    let source = normalized
        .strip_prefix("unittests ")
        .unwrap_or(normalized.as_str());
    if source == "src/lib.rs" {
        return Ok("lib".to_string());
    }
    if source == "src/main.rs" {
        return Ok("bin:<main>".to_string());
    }
    if let Some(name) = source.strip_prefix("src/bin/").and_then(rust_target_name) {
        return Ok(format!("bin:{name}"));
    }
    if let Some(name) = source.strip_prefix("tests/").and_then(rust_target_name) {
        return Ok(format!("test:{name}"));
    }
    if let Some(name) = source.strip_prefix("examples/").and_then(rust_target_name) {
        return Ok(format!("example:{name}"));
    }
    Err(format!(
        "unrecognized cargo test target announcement `{descriptor}`"
    ))
}

fn runner_target_name(executable: &str) -> Result<String, String> {
    let normalized = executable.replace('\\', "/");
    let file_name = std::path::Path::new(&normalized)
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("malformed cargo test executable path `{executable}`"))?;
    let name = file_name.strip_suffix(".exe").unwrap_or(file_name);
    let target = name
        .rsplit_once('-')
        .filter(|(_, hash)| {
            hash.len() >= 8 && hash.chars().all(|character| character.is_ascii_hexdigit())
        })
        .map_or(name, |(target, _)| target);
    if target.is_empty() {
        Err(format!("malformed cargo test executable target `{name}`"))
    } else {
        Ok(target.to_string())
    }
}

fn resolve_suite_identity(
    raw: &RawSuiteIdentity,
    requirements: &[LibtestSuite],
) -> Result<String, String> {
    let matches = requirements
        .iter()
        .filter(|requirement| target_matches(raw, requirement))
        .collect::<Vec<_>>();
    match matches.as_slice() {
        [requirement] => Ok(requirement.descriptor()),
        [] if requirements.is_empty() => Ok(format!("{}:{}", raw.runner, raw.target)),
        [] => Ok(format!("<unexpected:{}>:{}", raw.runner, raw.target)),
        _ => Err(format!(
            "cargo test target `{}` from runner `{}` is ambiguous across expected packages",
            raw.target, raw.runner
        )),
    }
}

fn target_matches(raw: &RawSuiteIdentity, requirement: &LibtestSuite) -> bool {
    match requirement.target {
        super::CargoTestTarget::Lib => {
            raw.target == "lib" && raw.runner == requirement.package.replace('-', "_")
        }
        super::CargoTestTarget::Bin(name) => {
            (raw.target == "bin:<main>"
                || raw.target == format!("bin:{name}")
                || raw.target == format!("bin:{}", name.replace('-', "_")))
                && raw.runner == name.replace('-', "_")
        }
        super::CargoTestTarget::IntegrationTest(name) => {
            (raw.target == requirement.target.descriptor()
                || raw.target == format!("test:{}", name.replace('-', "_")))
                && raw.runner == name.replace('-', "_")
        }
        super::CargoTestTarget::DocTests(name) => {
            raw.target == requirement.target.descriptor() && raw.runner == name.replace('-', "_")
        }
        super::CargoTestTarget::Default => false,
    }
}

fn rust_target_name(source: &str) -> Option<&str> {
    source
        .strip_suffix("/main.rs")
        .or_else(|| source.strip_suffix(".rs"))
        .filter(|name| !name.is_empty() && !name.contains('/'))
}

fn parse_running_count(line: &str) -> Result<Option<usize>, String> {
    let Some(rest) = line.strip_prefix("running ") else {
        return Ok(None);
    };
    let Some(number) = rest
        .strip_suffix(" tests")
        .or_else(|| rest.strip_suffix(" test"))
    else {
        return Err(format!("malformed libtest running count: {line}"));
    };
    number
        .parse()
        .map(Some)
        .map_err(|error| format!("malformed libtest running count `{number}`: {error}"))
}

fn parse_test_status(line: &str) -> Result<(&str, Option<TestStatus>), String> {
    let body = line
        .strip_prefix("test ")
        .ok_or_else(|| format!("malformed libtest status: {line}"))?;
    let (name, status) = body
        .rsplit_once(" ... ")
        .ok_or_else(|| format!("malformed libtest status: {line}"))?;
    if name.is_empty() {
        return Err(format!("malformed libtest status with empty name: {line}"));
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

fn parse_summary(line: &str) -> Result<LibtestSummary, String> {
    let body = line
        .strip_prefix("test result: ")
        .ok_or_else(|| format!("malformed libtest summary: {line}"))?;
    let (status, counts) = body
        .split_once(". ")
        .ok_or_else(|| format!("malformed libtest summary: {line}"))?;
    if !matches!(status, "ok" | "FAILED") {
        return Err(format!("malformed libtest summary status `{status}`"));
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
            let count = number
                .parse::<usize>()
                .map_err(|error| format!("malformed libtest summary count `{number}`: {error}"))?;
            if fields.insert(label, count).is_some() {
                return Err(format!(
                    "malformed libtest summary duplicated `{label}`: {line}"
                ));
            }
        }
    }
    let required = |label| {
        fields
            .get(label)
            .copied()
            .ok_or_else(|| format!("malformed libtest summary missing `{label}`: {line}"))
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
