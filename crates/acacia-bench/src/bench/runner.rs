#[path = "runner/timing.rs"]
mod timing;
use timing::{needs_quiet, timing_reason};
#[path = "runner/context.rs"]
mod context;
#[path = "runner/counted.rs"]
mod counted;
#[path = "runner/reference.rs"]
mod reference;
#[path = "runner/smoke.rs"]
pub(super) mod smoke;
#[path = "runner/workspace.rs"]
mod workspace;
use super::{
    execute::{self, Batch},
    metrics::{Metric, Sample},
    options::BenchOptions,
    registry::{BenchmarkSelection, BenchmarkTarget, within_cases},
    storage::{self, Artifact, Program, Run},
};
#[cfg(test)]
use acacia_bench::registry::Runner;
use context::qualify_context;
#[path = "runner/samples.rs"]
mod samples;
use samples::*;
use std::{collections::BTreeMap, path::Path};

/// What a run measures of one target: its program, and the baseline's beside
/// it unless `comparison_reason` says why the two cannot be compared.
struct Plan<'a> {
    target: &'a BenchmarkTarget,
    program: &'a Program,
    reference_target: BenchmarkTarget,
    reference: Option<&'a Program>,
    comparison_reason: Option<String>,
}

pub(super) fn run(root: &Path, selection: &BenchmarkSelection, options: &BenchOptions) -> Result<bool, String> {
    run_at(
        root,
        selection,
        options,
        &storage::namespace::Namespace::open(&storage::home()?, root, "run")?.directory,
    )
}

fn run_at(root: &Path, selection: &BenchmarkSelection, options: &BenchOptions, home: &Path) -> Result<bool, String> {
    let _storage = storage::retention::reserve(home)?;
    let key = &options.set;
    let mut artifact =
        super::prepare::build_at(root, selection, &options.set, options.engine_profile.as_deref(), home)?;
    let targets = selection.targets.iter().map(|target| target.id.clone()).collect();
    let baseline = options
        .baseline
        .as_deref()
        .map(|name| storage::reference_run(home, &options.set, name, &targets))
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
    let raw = home.join("raw").join(&attempt_id);
    let mut samples = Vec::new();
    let mut references = Vec::new();
    let mut sample_targets = BTreeMap::new();
    let plans = plans(
        &selection.targets,
        &artifact,
        baseline.as_ref(),
        &candidate_programs,
        &reference_programs,
    )?;
    let measurements = counted_measurements(selection, &plans, baseline.as_ref(), &raw, options.repeat);
    let mut counted = counted::collect(measurements, counted::width());
    let mut quiet_session = selection
        .targets
        .iter()
        .any(|target| needs_quiet(target, &target.cases.iter().map(String::as_str).collect::<Vec<_>>()))
        .then(|| super::quiet::Session::begin(options.quiet));
    for Plan {
        target,
        program,
        reference_target,
        reference,
        mut comparison_reason,
    } in plans
    {
        let mut context_seen = false;
        let grouped = target.grouped();
        let groups = if grouped {
            vec![None]
        } else {
            target.cases.iter().map(|case| Some(case.as_str())).collect()
        };
        for case in groups {
            let cases = case.map_or_else(
                || target.cases.iter().map(String::as_str).collect::<Vec<_>>(),
                |case| vec![case],
            );
            let reference = reference.filter(|_| in_baseline(baseline.as_ref(), &cases));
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
                    mark_failed(target, &cases, &format!("preparation: {reason}"), &mut samples);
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
                    warmup(program, reference, |executable, kind| {
                        if kind == "warmup-reference" && comparison_reason.is_some() {
                            return Ok(());
                        }
                        let result: Result<(), String> = (|| {
                            let measured_target = if kind == "warmup-candidate" {
                                target
                            } else {
                                &reference_target
                            };
                            let mut batch = execute::collect(measured_target, executable, case, &folder.join(kind))?;
                            for sample in &batch.samples {
                                sample_targets.insert(sample.id.clone(), target.id.clone());
                            }
                            if kind == "warmup-candidate" {
                                validate(target, &cases, &batch)?;
                            }
                            if kind == "warmup-candidate" && comparison_reason.is_none() {
                                comparison_reason = qualify_context(
                                    target,
                                    baseline_of(baseline.as_ref(), target)
                                        .map(|run| &run.artifact)
                                        .or(context_seen.then_some(&artifact)),
                                    &mut batch,
                                    None,
                                );
                            }
                            apply_limits(measured_target, &mut batch.samples);
                            let mut failures = Vec::new();
                            for sample in batch.samples {
                                if super::metrics::absolute(&sample)?.is_some() {
                                    println!(
                                        "{} WARMUP {} {} ({:?}) {:?}",
                                        if kind == "warmup-candidate" {
                                            "CANDIDATE"
                                        } else {
                                            "REFERENCE"
                                        },
                                        if sample.failed.is_some() { "FAILED" } else { "LIMIT" },
                                        sample.id,
                                        sample.metric,
                                        sample.failed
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
                for candidate in if repeat % 2 == 0 { [true, false] } else { [false, true] } {
                    let executable = if candidate {
                        Some(program)
                    } else {
                        reference.filter(|_| comparison_reason.is_none())
                    };
                    let Some(executable) = executable else {
                        continue;
                    };
                    let folder = folder.join(if candidate { "candidate" } else { "reference" });
                    let measured = counted.remove(&folder).unwrap_or_else(|| {
                        let target = if candidate { target } else { &reference_target };
                        execute::collect(target, executable, case, &folder)
                    });
                    let result = measured.and_then(|batch| {
                        if candidate {
                            validate(target, &cases, &batch)?;
                        }
                        Ok(batch)
                    });
                    let mut batch = match result {
                        Ok(batch) => batch,
                        Err(error) => {
                            mark_failed(
                                target,
                                &cases,
                                &error,
                                if candidate { &mut samples } else { &mut references },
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
                        if comparison_reason.is_none() {
                            comparison_reason = qualify_context(
                                target,
                                baseline_of(baseline.as_ref(), target)
                                    .map(|run| &run.artifact)
                                    .or(context_seen.then_some(&artifact)),
                                &mut batch,
                                previous.as_mut(),
                            );
                        }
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
                if let Some(reason) = timing_reason(target, timed, &current, previous.as_ref(), &mut quiet_session) {
                    for sample in &mut current.samples {
                        if sample.metric.quiet() {
                            sample.inconclusive = Some(reason.clone());
                        }
                    }
                    if let Some(previous) = &mut previous {
                        for sample in &mut previous.samples {
                            if sample.metric.quiet() {
                                sample.inconclusive = Some(reason.clone());
                            }
                        }
                    }
                }
                if let Some(reason) = &comparison_reason {
                    previous = None;
                    references.retain(|sample: &Sample| sample_targets.get(&sample.id) != Some(&target.id));
                    for sample in &mut samples {
                        if sample_targets.get(&sample.id) == Some(&target.id) {
                            storage::disqualify_environment(sample, reason);
                        }
                    }
                }
                let signature = repeat_signature(&current);
                if let Some(expected) = &mut expected {
                    let expected: &mut Vec<(String, String, Option<usize>)> = expected;
                    if expected.len() != signature.len()
                        || expected.iter().zip(&signature).any(|(old, new)| {
                            old.0 != new.0 || old.1 != new.1 || matches!((old.2, new.2), (Some(a), Some(b)) if a != b)
                        })
                    {
                        let error = format!("{label}: measurement identities or counts changed between repeats");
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
                context_seen = true;
                for (field, value) in current.context {
                    let field = format!("{}{field}", storage::target_prefix("runtime", &target.id));
                    artifact.fingerprint.insert(field, value);
                }
                if let Some(reason) = &comparison_reason {
                    for sample in &mut current.samples {
                        storage::disqualify_environment(sample, reason);
                    }
                }
                if let Some(baseline) = &baseline {
                    for sample in &mut current.samples {
                        if !baseline
                            .samples
                            .iter()
                            .any(|old| old.id == sample.id && old.metric == sample.metric)
                        {
                            storage::disqualify_environment(sample, &storage::missing_reason(baseline, sample));
                        }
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
    report(&completed)
}

/// The baseline, if it holds a sample of `target`.
fn baseline_of<'a>(baseline: Option<&'a Run>, target: &BenchmarkTarget) -> Option<&'a Run> {
    baseline.filter(|run| {
        run.samples
            .iter()
            .any(|sample| run.sample_targets.get(&sample.id) == Some(&target.id))
    })
}

/// Whether the baseline holds a sample of one of `cases`.
fn in_baseline(baseline: Option<&Run>, cases: &[&str]) -> bool {
    baseline.is_some_and(|run| run.samples.iter().any(|sample| within_cases(&sample.id, cases)))
}

/// Pair each target's program with the baseline's.
fn plans<'a>(
    targets: &'a [BenchmarkTarget],
    artifact: &Artifact,
    baseline: Option<&Run>,
    candidates: &'a [Program],
    references: &'a [Program],
) -> Result<Vec<Plan<'a>>, String> {
    targets
        .iter()
        .map(|target| {
            let program = candidates
                .iter()
                .find(|program| program.target == target.id)
                .ok_or_else(|| format!("{} is not prepared", target.id))?;
            let comparison_reason = baseline_of(baseline, target)
                .and_then(|run| storage::environment_difference(artifact, &run.artifact, &target.id, false));
            let reference = references
                .iter()
                .find(|program| program.target == target.id && comparison_reason.is_none());
            Ok(Plan {
                target,
                program,
                reference_target: reference::target(target, baseline),
                reference,
                comparison_reason,
            })
        })
        .collect()
}

/// Every measurement of `plans` that can run beside others, with its raw
/// output under `raw`.
fn counted_measurements<'a>(
    selection: &BenchmarkSelection,
    plans: &'a [Plan<'a>],
    baseline: Option<&Run>,
    raw: &Path,
    repeats: usize,
) -> Vec<counted::Measurement<'a>> {
    let mut measurements = Vec::new();
    for plan in plans {
        let prepared = !plan.program.environment.contains_key("ACACIA_BENCH_UNAVAILABLE")
            && !plan.program.environment.contains_key("ACACIA_BENCH_PREPARATION_FAILED");
        if !prepared || !counted::side_by_side(selection, plan.target) {
            continue;
        }
        for case in &plan.target.cases {
            for repeat in 0..repeats {
                let folder = raw.join(&plan.target.id).join(case).join(repeat.to_string());
                measurements.push(counted::Measurement {
                    target: plan.target,
                    program: plan.program,
                    case,
                    folder: folder.join("candidate"),
                });
                if let Some(program) = plan.reference.filter(|_| in_baseline(baseline, &[case])) {
                    measurements.push(counted::Measurement {
                        target: &plan.reference_target,
                        program,
                        case,
                        folder: folder.join("reference"),
                    });
                }
            }
        }
    }
    measurements
}

/// Print what `run` measured and which samples failed or broke a limit. `true`
/// means that the run is inconclusive.
fn report(run: &Run) -> Result<bool, String> {
    for line in run.samples.iter().filter_map(super::metrics::value_line) {
        println!("{line}");
    }
    let mut inconclusive = run.samples.iter().any(|sample| sample.inconclusive.is_some());
    let mut failed = false;
    for sample in &run.samples {
        if super::metrics::absolute(sample)?.is_some() {
            if let Some(error) = &sample.failed {
                println!("FAILED {} ({:?}): {error}", sample.id, sample.metric);
            } else {
                println!("LIMIT {} ({:?})", sample.id, sample.metric);
            }
            failed = true;
        }
    }
    for sample in run.reference.iter().flatten() {
        if super::metrics::absolute(sample)?.is_some() {
            inconclusive = true;
            if let Some(reason) = &sample.failed {
                println!("REFERENCE FAILED {} ({:?}): {reason}", sample.id, sample.metric);
            } else {
                println!("REFERENCE LIMIT {} ({:?})", sample.id, sample.metric);
            }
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
                (sample.inconclusive.is_none() && sample.failed.is_none()).then_some(sample.values.len()),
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

#[cfg(test)]
#[path = "../tests/bench/runner/mod.rs"]
mod tests;
