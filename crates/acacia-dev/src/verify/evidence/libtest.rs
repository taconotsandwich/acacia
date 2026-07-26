use std::collections::{BTreeMap, BTreeSet};

use super::{captured_output, LibtestTarget};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TestStatus {
    Passed,
    Failed,
    Ignored,
}

#[derive(Default)]
struct LibtestObservation {
    executed: usize,
    suites: usize,
    tests: BTreeMap<String, Vec<TestStatus>>,
}

#[derive(Default)]
struct SuiteObservation {
    announced: usize,
    passed: usize,
    failed: usize,
    ignored: usize,
    names: BTreeSet<String>,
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

    fn emitted(&self) -> Result<usize, String> {
        checked_sum(
            [self.passed, self.failed, self.ignored],
            "emitted test status count",
        )
    }
}

pub(super) fn qualify_libtest(
    target: &LibtestTarget,
    stdout: Option<&str>,
    stderr: Option<&str>,
) -> Result<String, String> {
    let output = captured_output(stdout, stderr)?;
    let observation = LibtestObservation::parse(&output)?;
    for required in &target.required_tests {
        match observation.tests.get(*required) {
            Some(statuses) if statuses.iter().all(|status| *status == TestStatus::Passed) => {}
            Some(statuses) if statuses.contains(&TestStatus::Failed) => {
                return Err(format!(
                    "required libtest `{required}` failed in at least one of {} discovered suites",
                    statuses.len()
                ))
            }
            Some(statuses) => {
                return Err(format!(
                "required libtest `{required}` was ignored in at least one of {} discovered suites",
                statuses.len()
            ))
            }
            None => return Err(format!("required libtest `{required}` was not discovered")),
        }
    }
    if observation.executed < target.minimum_executed {
        return Err(format!(
            "libtest executed {} tests; required at least {}",
            observation.executed, target.minimum_executed
        ));
    }
    Ok(format!(
        "qualified {} executed tests across {} libtest suite{}",
        observation.executed,
        observation.suites,
        if observation.suites == 1 { "" } else { "s" }
    ))
}

impl LibtestObservation {
    fn parse(output: &str) -> Result<Self, String> {
        let mut observation = Self::default();
        let mut suite = None;
        for line in output.lines().map(str::trim) {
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
                let executed =
                    checked_sum([summary.passed, summary.failed], "executed test count")?;
                observation.executed =
                    observation.executed.checked_add(executed).ok_or_else(|| {
                        "malformed libtest output: executed test count overflowed usize".to_string()
                    })?;
                observation.suites = observation.suites.checked_add(1).ok_or_else(|| {
                    "malformed libtest output: suite count overflowed usize".to_string()
                })?;
                continue;
            }
            if line.starts_with("test ") && line.contains(" ... ") {
                let (name, status) = parse_test_status(line)?;
                let active = suite.as_mut().ok_or_else(|| {
                    format!("malformed libtest output: test status outside a suite: {line}")
                })?;
                if !active.names.insert(name.to_string()) {
                    return Err(format!(
                        "malformed libtest output: duplicate test name `{name}` within one suite"
                    ));
                }
                observation
                    .tests
                    .entry(name.to_string())
                    .or_default()
                    .push(status);
                active.record(status)?;
            }
        }
        if suite.is_some() {
            return Err(
                "malformed libtest output: running count has no result summary".to_string(),
            );
        }
        if observation.suites == 0 {
            return Err("libtest output contained no test result summary".to_string());
        }
        Ok(observation)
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

fn parse_test_status(line: &str) -> Result<(&str, TestStatus), String> {
    let body = line
        .strip_prefix("test ")
        .ok_or_else(|| format!("malformed libtest status: {line}"))?;
    let (name, status) = body
        .rsplit_once(" ... ")
        .ok_or_else(|| format!("malformed libtest status: {line}"))?;
    if name.is_empty() {
        return Err(format!("malformed libtest status with empty name: {line}"));
    }
    let status = match status {
        "ok" => TestStatus::Passed,
        "FAILED" => TestStatus::Failed,
        "ignored" => TestStatus::Ignored,
        status if status.starts_with("ignored,") => TestStatus::Ignored,
        _ => return Err(format!("malformed libtest status: {line}")),
    };
    Ok((name, status))
}

struct LibtestSummary {
    ok: bool,
    passed: usize,
    failed: usize,
    ignored: usize,
    measured: usize,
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
    required("filtered out")?;
    Ok(LibtestSummary {
        ok: status == "ok",
        passed: required("passed")?,
        failed: required("failed")?,
        ignored: required("ignored")?,
        measured: required("measured")?,
    })
}
