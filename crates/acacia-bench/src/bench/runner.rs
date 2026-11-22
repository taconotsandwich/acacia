#[path = "runner/timing.rs"]
mod timing;
use timing::{needs_quiet, timing_reason};
#[path = "runner/context.rs"]
mod context;
#[path = "runner/reference.rs"]
mod reference;
#[path = "runner/workspace.rs"]
mod workspace;
use super::{
    execute::{self, Batch},
    metrics::{Metric, Sample},
    options::BenchOptions,
    registry::{BenchmarkSelection, BenchmarkTarget},
    storage::{self, Artifact, Program, Run},
};
#[cfg(test)]
use acacia_bench::registry::Runner;
use context::qualify_context;
use std::{collections::BTreeMap, path::Path};

pub(super) fn run(
    root: &Path,
    selection: &BenchmarkSelection,
    options: &BenchOptions,
) -> Result<bool, String> {
    run_at(
        root,
        selection,
        options,
        &storage::namespace::Namespace::open(&storage::home()?, root, "run")?.directory,
    )
}

fn run_at(
    root: &Path,
    selection: &BenchmarkSelection,
    options: &BenchOptions,
    home: &Path,
) -> Result<bool, String> {
    let _storage = storage::retention::reserve(home)?;
    let key = &options.set;
    let mut artifact = super::prepare::build_at(root, selection, &options.set, home)?;
    let baseline = options
        .baseline
        .as_deref()
        .map(|name| storage::reference_run(home, &options.set, name))
        .transpose()?
        .flatten();
    let attempt_id = storage::identity();
    let working = workspace::Workspace::new(home, &attempt_id)?;
    let candidate_programs = working.prepare(home, &artifact, "candidate")?;
    let reference_programs = baseline
        .as_ref()
        .map(|run| working.prepare(home, &run.artifact, "reference"))
        .transpose()?
        .unwrap_or_default();
    let mut quiet_session = selection
        .targets
        .iter()
        .any(|target| {
            needs_quiet(
                target,
                &target.cases.iter().map(String::as_str).collect::<Vec<_>>(),
            )
        })
        .then(|| super::quiet::Session::begin(options.quiet));
    let raw = home.join("raw").join(&attempt_id);
    let mut samples = Vec::new();
    let mut references = Vec::new();
    let mut sample_targets = BTreeMap::new();
    for target in &selection.targets {
        let reference_target = reference::target(target, baseline.as_ref());
        let program = candidate_programs
            .iter()
            .find(|program| program.target == target.id)
            .ok_or_else(|| format!("{} is not prepared", target.id))?
            .clone();
        let comparison_reason = baseline
            .as_ref()
            .filter(|run| run.sample_targets.values().any(|owner| owner == &target.id))
            .and_then(|run| {
                storage::environment_difference(&artifact, &run.artifact, &target.id, false)
            });
        let reference = reference_programs
            .iter()
            .find(|program| program.target == target.id && comparison_reason.is_none());
        let grouped = target.grouped();
        let groups = if grouped {
            vec![None]
        } else {
            target
                .cases
                .iter()
                .map(|case| Some(case.as_str()))
                .collect()
        };
        for case in groups {
            let cases = case.map_or_else(
                || target.cases.iter().map(String::as_str).collect::<Vec<_>>(),
                |case| vec![case],
            );
            let reference = reference.filter(|_| {
                baseline.as_ref().is_some_and(|run| {
                    run.samples
                        .iter()
                        .any(|sample| within_cases(&sample.id, &cases))
                })
            });
            let timed = needs_quiet(target, &cases);
            for sample in unqualified(target, &cases, "").samples {
                sample_targets.insert(sample.id, target.id.clone());
            }
            let mut expected = None;
            'repeats: for repeat in 0..options.repeat {
                let label = case.unwrap_or(&target.id);
                let folder = raw.join(&target.id).join(label).join(repeat.to_string());
                let reason = program
                    .environment
                    .get("ACACIA_BENCH_UNAVAILABLE")
                    .map(|value| format!("UNAVAILABLE {value}"));
                if let Some(reason) = program.environment.get("ACACIA_BENCH_PREPARATION_FAILED") {
                    mark_failed(
                        target,
                        &cases,
                        &format!("preparation: {reason}"),
                        &mut samples,
                    );
                    break 'repeats;
                }
                if let Some(reason) = reason {
                    mark_unqualified(
                        target,
                        &cases,
                        &reason,
                        &mut samples,
                        reference.map(|_| &mut references),
                    );
                    println!("INCONCLUSIVE {label}: {reason}");
                    continue;
                }
                if timed && repeat == 0 {
                    warmup(&program, reference, |executable, kind| {
                        let result: Result<(), String> = (|| {
                            let measured_target = if kind == "warmup-candidate" {
                                target
                            } else {
                                &reference_target
                            };
                            let mut batch = execute::collect(
                                measured_target,
                                executable,
                                case,
                                &folder.join(kind),
                            )?;
                            for sample in &batch.samples {
                                sample_targets.insert(sample.id.clone(), target.id.clone());
                            }
                            if kind == "warmup-candidate" {
                                validate(target, &cases, &batch)?;
                            }
                            apply_limits(measured_target, &mut batch.samples);
                            let mut failures = Vec::new();
                            for sample in batch.samples {
                                if super::metrics::absolute(&sample)?
                                    == Some(super::metrics::Verdict::Regression)
                                {
                                    println!(
                                        "{} WARMUP LIMIT {} ({:?})",
                                        if kind == "warmup-candidate" {
                                            "CANDIDATE"
                                        } else {
                                            "REFERENCE"
                                        },
                                        sample.id,
                                        sample.metric
                                    );
                                    failures.push(sample);
                                }
                            }
                            if kind == "warmup-candidate" {
                                merge(&mut samples, failures);
                            } else {
                                merge(&mut references, failures);
                            }
                            Ok(())
                        })();
                        if let Err(error) = result {
                            mark_failed(
                                target,
                                &cases,
                                &error,
                                if kind == "warmup-candidate" {
                                    &mut samples
                                } else {
                                    &mut references
                                },
                            );
                            println!("FAILED {label} {kind}: {error}; raw: {}", folder.display());
                        }
                        Ok(())
                    })?;
                }
                let mut current = None;
                let mut previous = None;
                for candidate in if repeat % 2 == 0 {
                    [false, true]
                } else {
                    [true, false]
                } {
                    let executable = if candidate { Some(&program) } else { reference };
                    let Some(executable) = executable else {
                        continue;
                    };
                    let result = execute::collect(
                        if candidate { target } else { &reference_target },
                        executable,
                        case,
                        &folder.join(if candidate { "candidate" } else { "reference" }),
                    )
                    .and_then(|batch| {
                        if candidate {
                            validate(target, &cases, &batch)?;
                        }
                        Ok(batch)
                    });
                    let batch = match result {
                        Ok(batch) => batch,
                        Err(error) => {
                            mark_failed(
                                target,
                                &cases,
                                &error,
                                if candidate {
                                    &mut samples
                                } else {
                                    &mut references
                                },
                            );
                            println!(
                                "{} FAILED {label}: {error}; raw: {}",
                                if candidate { "CANDIDATE" } else { "REFERENCE" },
                                folder.display()
                            );
                            continue;
                        }
                    };
                    for sample in &batch.samples {
                        sample_targets.insert(sample.id.clone(), target.id.clone());
                    }
                    if candidate {
                        current = Some(batch);
                    } else {
                        previous = Some(batch);
                    }
                }
                let Some(mut current) = current else {
                    if let Some(mut previous) = previous {
                        apply_limits(&reference_target, &mut previous.samples);
                        merge(&mut references, previous.samples);
                    }
                    continue 'repeats;
                };
                if let Some(reason) = timing_reason(
                    target,
                    timed,
                    &current,
                    previous.as_ref(),
                    &mut quiet_session,
                ) {
                    for sample in &mut current.samples {
                        if sample.metric.time() {
                            sample.inconclusive = Some(reason.clone());
                        }
                    }
                    if let Some(previous) = &mut previous {
                        for sample in &mut previous.samples {
                            if sample.metric.time() {
                                sample.inconclusive = Some(reason.clone());
                            }
                        }
                    }
                }
                let runtime_prefix = storage::target_prefix("runtime", &target.id);
                let expected_context = baseline
                    .as_ref()
                    .filter(|_| comparison_reason.is_none())
                    .filter(|run| {
                        run.artifact
                            .programs
                            .iter()
                            .any(|program| program.target == target.id)
                    })
                    .map(|run| &run.artifact)
                    .or_else(|| {
                        artifact
                            .fingerprint
                            .keys()
                            .any(|field| field.starts_with(&runtime_prefix))
                            .then_some(&artifact)
                    });
                if let Err(error) =
                    qualify_context(target, expected_context, &mut current, previous.as_mut())
                {
                    mark_failed(target, &cases, &error, &mut samples);
                    println!("FAILED {label}: {error}; raw: {}", folder.display());
                }
                let signature = repeat_signature(&current);
                if let Some(expected) = &mut expected {
                    let expected: &mut Vec<(String, String, Option<usize>)> = expected;
                    if expected.len() != signature.len()
                        || expected.iter().zip(&signature).any(|(old, new)| {
                            old.0 != new.0
                                || old.1 != new.1
                                || matches!((old.2, new.2), (Some(a), Some(b)) if a != b)
                        })
                    {
                        let error = format!(
                            "{label}: measurement identities or counts changed between repeats"
                        );
                        mark_failed(target, &cases, &error, &mut samples);
                        println!("FAILED {label}: {error}; raw: {}", folder.display());
                    } else {
                        for (old, new) in expected.iter_mut().zip(signature) {
                            old.2 = old.2.or(new.2);
                        }
                    }
                } else {
                    expected = Some(signature);
                }
                for (field, value) in current.context {
                    let field = format!("{}{field}", storage::target_prefix("runtime", &target.id));
                    artifact.fingerprint.insert(field, value);
                }
                if let Some(reason) = &comparison_reason {
                    for sample in &mut current.samples {
                        sample.inconclusive.get_or_insert_with(|| reason.clone());
                    }
                }
                apply_limits(target, &mut current.samples);
                println!(
                    "MEASURE {label} repeat={} metrics={}",
                    repeat + 1,
                    current.samples.len()
                );
                merge(&mut samples, current.samples);
                if let Some(mut previous) = previous {
                    apply_limits(&reference_target, &mut previous.samples);
                    merge(&mut references, previous.samples);
                }
            }
        }
    }
    let mut inconclusive = samples.iter().any(|sample| sample.inconclusive.is_some());
    let completed = Run {
        id: attempt_id,
        artifact,
        samples,
        reference: baseline.as_ref().map(|_| references),
        baseline_name: options.baseline.clone(),
        sample_targets,
        absent: BTreeMap::new(),
    };
    let result = storage::publish_run(home, key, &completed)?;
    println!("RESULT {}", result.display());
    let mut failed = false;
    for sample in &completed.samples {
        if super::metrics::absolute(sample)? == Some(super::metrics::Verdict::Regression) {
            if let Some(error) = &sample.failed {
                println!("FAILED {} ({:?}): {error}", sample.id, sample.metric);
            } else {
                println!("LIMIT {} ({:?})", sample.id, sample.metric);
            }
            failed = true;
        }
    }
    for sample in completed.reference.iter().flatten() {
        if super::metrics::absolute(sample)? == Some(super::metrics::Verdict::Regression) {
            inconclusive = true;
            println!(
                "REFERENCE {} {} ({:?})",
                if sample.failed.is_some() {
                    "FAILED"
                } else {
                    "LIMIT"
                },
                sample.id,
                sample.metric
            );
        }
    }
    if failed {
        Err("benchmark workload failed or absolute limit breached".into())
    } else {
        Ok(inconclusive)
    }
}

fn repeat_signature(batch: &Batch) -> Vec<(String, String, Option<usize>)> {
    let mut signature = batch
        .samples
        .iter()
        .map(|sample| {
            (
                sample.id.clone(),
                format!("{:?}", sample.metric),
                (sample.inconclusive.is_none() && sample.failed.is_none())
                    .then_some(sample.values.len()),
            )
        })
        .collect::<Vec<_>>();
    signature.sort_by(|left, right| (&left.0, &left.1).cmp(&(&right.0, &right.1)));
    signature
}

fn warmup(
    candidate: &Program,
    reference: Option<&Program>,
    mut collect: impl FnMut(&Program, &str) -> Result<(), String>,
) -> Result<(), String> {
    collect(candidate, "warmup-candidate")?;
    if let Some(reference) = reference {
        collect(reference, "warmup-reference")?;
    }
    Ok(())
}

fn mark_failed(target: &BenchmarkTarget, cases: &[&str], reason: &str, samples: &mut Vec<Sample>) {
    for sample in &mut *samples {
        if within_cases(&sample.id, cases) {
            sample.failed.get_or_insert_with(|| reason.into());
        }
    }
    let mut failures = unqualified(target, cases, "").samples;
    for sample in &mut failures {
        sample.inconclusive = None;
        sample.failed = Some(reason.into());
    }
    merge(samples, failures);
}

fn mark_unqualified(
    target: &BenchmarkTarget,
    cases: &[&str],
    reason: &str,
    samples: &mut Vec<Sample>,
    reference: Option<&mut Vec<Sample>>,
) {
    for destination in std::iter::once(samples).chain(reference) {
        for sample in &mut *destination {
            if cases
                .iter()
                .any(|case| sample.id == *case || sample.id.starts_with(&format!("{case}.")))
            {
                sample.inconclusive = Some(reason.into());
            }
        }
        merge(destination, unqualified(target, cases, reason).samples);
    }
}

fn metric(target: &BenchmarkTarget, case: &str) -> Metric {
    target
        .case_metrics
        .get(case)
        .cloned()
        .unwrap_or_else(|| target.metric.clone())
}

fn unqualified(target: &BenchmarkTarget, cases: &[&str], reason: &str) -> Batch {
    let mut samples: Vec<_> = cases
        .iter()
        .map(|case| Sample {
            id: (*case).into(),
            metric: metric(target, case),
            values: Vec::new(),
            absolute_limit: None,
            minimum_limit: None,
            inconclusive: Some(reason.into()),
            failed: None,
        })
        .collect();
    for bound in target
        .bounds
        .iter()
        .map(|bound| {
            (
                bound.case.as_str(),
                bound.metric.clone(),
                bound.maximum,
                bound.minimum,
            )
        })
        .chain(
            target
                .required_outputs
                .iter()
                .map(|output| (output.case.as_str(), output.metric.clone(), None, None)),
        )
    {
        let (case, metric, maximum, minimum) = bound;
        if within_cases(case, cases)
            && !samples
                .iter()
                .any(|sample| sample.id == case && sample.metric == metric)
        {
            samples.push(Sample {
                id: case.into(),
                metric,
                values: Vec::new(),
                absolute_limit: maximum,
                minimum_limit: minimum,
                inconclusive: Some(reason.into()),
                failed: None,
            });
        }
    }
    apply_limits(target, &mut samples);
    Batch {
        samples,
        context: BTreeMap::new(),
    }
}

fn within_cases(id: &str, cases: &[&str]) -> bool {
    cases
        .iter()
        .any(|case| id == *case || id.starts_with(&format!("{case}.")))
}

fn validate(target: &BenchmarkTarget, cases: &[&str], batch: &Batch) -> Result<(), String> {
    for case in cases {
        if !batch.samples.iter().any(|sample| {
            (sample.id == *case || sample.id.starts_with(&format!("{case}.")))
                && sample.metric == metric(target, case)
        }) {
            return Err(format!(
                "{}: missing required measurement {case} ({:?})",
                target.id,
                metric(target, case)
            ));
        }
    }
    for bound in &target.bounds {
        if within_cases(&bound.case, cases)
            && !batch
                .samples
                .iter()
                .any(|sample| sample.id == bound.case && sample.metric == bound.metric)
        {
            return Err(format!(
                "{}: missing required bounded measurement {} ({:?})",
                target.id, bound.case, bound.metric
            ));
        }
    }
    for output in &target.required_outputs {
        if within_cases(&output.case, cases)
            && !batch
                .samples
                .iter()
                .any(|sample| sample.id == output.case && sample.metric == output.metric)
        {
            return Err(format!(
                "{}: missing required output {} ({:?})",
                target.id, output.case, output.metric
            ));
        }
    }
    for sample in &batch.samples {
        if !cases
            .iter()
            .any(|case| sample.id == *case || sample.id.starts_with(&format!("{case}.")))
        {
            return Err(format!(
                "{} emitted an unregistered case {}",
                target.id, sample.id
            ));
        }
    }
    Ok(())
}

fn merge(destination: &mut Vec<Sample>, source: Vec<Sample>) {
    for mut sample in source {
        if let Some(previous) = destination
            .iter_mut()
            .find(|previous| previous.id == sample.id && previous.metric == sample.metric)
        {
            previous.values.append(&mut sample.values);
            if sample.inconclusive.is_some() {
                previous.inconclusive = sample.inconclusive;
            }
            if previous.failed.is_none() {
                previous.failed = sample.failed;
            }
        } else {
            destination.push(sample);
        }
    }
}

fn apply_limits(target: &BenchmarkTarget, samples: &mut [Sample]) {
    for sample in samples {
        if let Some(bound) = target
            .bounds
            .iter()
            .find(|bound| bound.case == sample.id && bound.metric == sample.metric)
        {
            sample.minimum_limit = bound.minimum;
            sample.absolute_limit = bound.maximum;
        }
    }
}

#[cfg(test)]
#[path = "../tests/bench/runner/mod.rs"]
mod tests;
