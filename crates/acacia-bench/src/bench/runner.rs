use super::{
    execute::{self, Batch},
    metrics::{Metric, Sample},
    options::BenchOptions,
    registry::{BenchmarkSelection, BenchmarkTarget},
    storage::{self, Artifact, Program, Run},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub(super) fn run(
    root: &Path,
    selection: &BenchmarkSelection,
    options: &BenchOptions,
) -> Result<bool, String> {
    let home = storage::home()?;
    let key = format!("{}-{}", super::provenance::workspace_key(root), options.set);
    let attempt = storage::begin_run(
        &home,
        &key,
        Artifact {
            id: "unprepared".into(),
            provenance: super::provenance::source(root)?,
            fingerprint: BTreeMap::new(),
            programs: Vec::new(),
        },
        options.baseline.clone(),
    )?;
    let mut artifact: Artifact = storage::read(&home.join("prepared").join(format!("{key}.json")))?;
    if artifact.provenance != super::provenance::source(root)?
        || artifact.fingerprint != super::provenance::environment(root, selection)?
    {
        return Err(
            "prepared source/configuration/environment changed; run bench build first".into(),
        );
    }
    if artifact.programs.len() != selection.targets.len() {
        return Err("prepared selection changed; rebuild first".into());
    }
    let baseline = options
        .baseline
        .as_deref()
        .map(|name| storage::baseline_run(&home, name))
        .transpose()?;
    if let Some(baseline) = &baseline {
        for (field, value) in &artifact.fingerprint {
            if baseline.artifact.fingerprint.get(field) != Some(value) {
                return Err(format!("paired baseline environment differs at {field}"));
            }
        }
    }
    let reservation = selection
        .targets
        .iter()
        .any(|target| {
            needs_quiet(
                target,
                &target.cases.iter().map(String::as_str).collect::<Vec<_>>(),
            )
        })
        .then(|| super::quiet::reserve(&home));
    let mut quiet_session = reservation.as_ref().map(|reservation| match reservation {
        Ok(_) => super::quiet::Session::begin(options.quiet),
        Err(error) => Err(error.clone()),
    });
    let raw = home.join("raw").join(&attempt.id);
    let mut samples = Vec::new();
    let mut references = Vec::new();
    let mut sample_targets = BTreeMap::new();
    for target in &selection.targets {
        let program = find_program(&artifact, target)?.clone();
        let reference = baseline
            .as_ref()
            .map(|baseline| find_program(&baseline.artifact, target))
            .transpose()?;
        let grouped = matches!(
            target.runner.as_str(),
            "cargo-example"
                | "cargo-counter"
                | "bundle-size"
                | "ci-backends"
                | "dotnet-example"
                | "cargo-test"
        );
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
            let timed = needs_quiet(target, &cases);
            for sample in unqualified(target, &cases, "").samples {
                sample_targets.insert(sample.id, target.id.clone());
            }
            let mut expected = None;
            'repeats: for repeat in 0..options.repeat {
                let label = case.unwrap_or(&target.id);
                let folder = raw.join(&target.id).join(label).join(repeat.to_string());
                let reason = if timed {
                    quiet_reason(&mut quiet_session)
                } else {
                    None
                };
                let unsupported =
                    (!cfg!(target_os = "linux") && instruction_target(target)).then_some("linux");
                if let Some(capability) = unsupported
                    && !options.allowed_unavailable.contains(capability)
                {
                    return Err(format!(
                        "{} requires {capability} instruction gating",
                        target.id
                    ));
                }
                let unavailable = program.environment.get("ACACIA_BENCH_UNAVAILABLE");
                if let Some(capability) = unavailable
                    && !options.allowed_unavailable.contains(capability)
                {
                    return Err(format!(
                        "{} requires unavailable {capability}; explicitly allow it to report inconclusive",
                        target.id
                    ));
                }
                let reason = reason
                    .or_else(|| unsupported.map(|value| format!("UNAVAILABLE {value}")))
                    .or_else(|| unavailable.map(|value| format!("UNAVAILABLE {value}")));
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
                    let result = warmup(&program, reference, |executable, kind| {
                        execute::collect(root, target, executable, case, &folder.join(kind))
                            .map(|_| ())
                    });
                    if let Err(error) = result {
                        let Some(reason) = failure_reason(
                            target,
                            options,
                            quiet_reason(&mut quiet_session),
                            &error,
                        ) else {
                            return Err(error);
                        };
                        mark_unqualified(
                            target,
                            &cases,
                            &reason,
                            &mut samples,
                            reference.map(|_| &mut references),
                        );
                        println!("INCONCLUSIVE {label}: {reason}; raw: {}", folder.display());
                        continue 'repeats;
                    }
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
                        root,
                        target,
                        executable,
                        case,
                        &folder.join(if candidate { "candidate" } else { "reference" }),
                    );
                    let batch = match result {
                        Ok(batch) => batch,
                        Err(error) => {
                            let noise = if timed {
                                quiet_reason(&mut quiet_session)
                            } else {
                                None
                            };
                            let Some(reason) = failure_reason(target, options, noise, &error)
                            else {
                                return Err(error);
                            };
                            mark_unqualified(
                                target,
                                &cases,
                                &reason,
                                &mut samples,
                                reference.map(|_| &mut references),
                            );
                            println!("INCONCLUSIVE {label}: {reason}; raw: {}", folder.display());
                            continue 'repeats;
                        }
                    };
                    validate(target, &cases, &batch)?;
                    if candidate {
                        current = Some(batch);
                    } else {
                        previous = Some(batch);
                    }
                }
                let mut current = current.ok_or("candidate batch was not executed")?;
                if let Some(reason) = if timed {
                    quiet_reason(&mut quiet_session)
                } else {
                    None
                } {
                    for sample in &mut current.samples {
                        sample.inconclusive = Some(reason.clone());
                    }
                    if let Some(previous) = &mut previous {
                        for sample in &mut previous.samples {
                            sample.inconclusive = Some(reason.clone());
                        }
                    }
                }
                let runtime_prefix = format!("runtime.{}.", target.id);
                let expected_context = baseline.as_ref().map(|run| &run.artifact).or_else(|| {
                    artifact
                        .fingerprint
                        .keys()
                        .any(|field| field.starts_with(&runtime_prefix))
                        .then_some(&artifact)
                });
                qualify_context(target, expected_context, &mut current, previous.as_mut())?;
                for batch in std::iter::once(&current).chain(previous.as_ref()) {
                    for sample in &batch.samples {
                        sample_targets.insert(sample.id.clone(), target.id.clone());
                    }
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
                        return Err(format!(
                            "{label}: measurement identities or counts changed between repeats"
                        ));
                    }
                    for (old, new) in expected.iter_mut().zip(signature) {
                        old.2 = old.2.or(new.2);
                    }
                } else {
                    expected = Some(signature);
                }
                for (field, value) in current.context {
                    let field = format!("runtime.{}.{}", target.id, field);
                    if artifact
                        .fingerprint
                        .insert(field, value.clone())
                        .is_some_and(|old| old != value)
                    {
                        return Err("runtime device changed across repeats".into());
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
                    apply_limits(target, &mut previous.samples);
                    merge(&mut references, previous.samples);
                }
            }
        }
    }
    let inconclusive = samples.iter().any(|sample| sample.inconclusive.is_some());
    let result = storage::publish_run(
        &home,
        &key,
        &Run {
            id: attempt.id,
            artifact,
            samples,
            reference: baseline.as_ref().map(|_| references),
            baseline_name: options.baseline.clone(),
            sample_targets,
        },
    )?;
    println!("RESULT {}", result.display());
    Ok(inconclusive)
}

fn repeat_signature(batch: &Batch) -> Vec<(String, String, Option<usize>)> {
    let mut signature = batch
        .samples
        .iter()
        .map(|sample| {
            (
                sample.id.clone(),
                format!("{:?}", sample.metric),
                sample.inconclusive.is_none().then_some(sample.values.len()),
            )
        })
        .collect::<Vec<_>>();
    signature.sort_by(|left, right| (&left.0, &left.1).cmp(&(&right.0, &right.1)));
    signature
}

fn quiet_reason(session: &mut Option<Result<super::quiet::Session, String>>) -> Option<String> {
    match session.as_mut()? {
        Ok(session) => session.reason(),
        Err(error) => Some(error.clone()),
    }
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

fn needs_quiet(target: &BenchmarkTarget, cases: &[&str]) -> bool {
    target.runner != "ci-backends"
        && (target.quiet
            || target.bounds.iter().any(|bound| {
                within_cases(&bound.case, cases)
                    && matches!(bound.metric, Metric::Nanoseconds | Metric::GpuNanoseconds)
            })
            || cases.iter().any(|case| {
                matches!(
                    metric(target, case),
                    Metric::Nanoseconds | Metric::GpuNanoseconds
                )
            }))
}

fn qualify_context(
    target: &BenchmarkTarget,
    baseline: Option<&Artifact>,
    current: &mut Batch,
    previous: Option<&mut Batch>,
) -> Result<(), String> {
    let prefix = format!("runtime.{}.", target.id);
    let fields: BTreeSet<_> = current
        .context
        .keys()
        .chain(
            previous
                .as_ref()
                .into_iter()
                .flat_map(|batch| batch.context.keys()),
        )
        .cloned()
        .chain(
            baseline
                .into_iter()
                .flat_map(|artifact| artifact.fingerprint.keys())
                .filter_map(|field| field.strip_prefix(&prefix).map(str::to_owned)),
        )
        .collect();
    let mut missing = Vec::new();
    for field in fields {
        let candidate = current.context.get(&field);
        if let Some(artifact) = baseline {
            let expected = artifact.fingerprint.get(&format!("{prefix}{field}"));
            match (candidate, expected) {
                (Some(candidate), Some(expected)) if candidate != expected => {
                    return Err(format!(
                        "{}: runtime context differs from baseline at {field}",
                        target.id
                    ));
                }
                (None, _) | (_, None) => missing.push(field.clone()),
                _ => {}
            }
        }
        if let Some(reference) = &previous {
            match (candidate, reference.context.get(&field)) {
                (Some(candidate), Some(reference)) if candidate != reference => {
                    return Err(format!(
                        "{}: paired runtime context differs at {field}",
                        target.id
                    ));
                }
                (None, _) | (_, None) => missing.push(field),
                _ => {}
            }
        }
    }
    if !missing.is_empty() {
        missing.sort();
        missing.dedup();
        let reason = format!(
            "runtime context missing for {}: {}",
            target.id,
            missing.join(", ")
        );
        for sample in &mut current.samples {
            sample.inconclusive.get_or_insert_with(|| reason.clone());
        }
        if let Some(previous) = previous {
            for sample in &mut previous.samples {
                sample.inconclusive.get_or_insert_with(|| reason.clone());
            }
        }
    }
    Ok(())
}

fn failure_reason(
    target: &BenchmarkTarget,
    options: &BenchOptions,
    noise: Option<String>,
    error: &str,
) -> Option<String> {
    noise.or_else(|| {
        target
            .capabilities
            .iter()
            .find(|capability| {
                options.allowed_unavailable.contains(*capability)
                    && error.contains(&format!("ACACIA_BENCH_UNAVAILABLE:{capability}"))
            })
            .map(|capability| format!("UNAVAILABLE {capability}"))
    })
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

fn find_program<'a>(
    artifact: &'a Artifact,
    target: &BenchmarkTarget,
) -> Result<&'a Program, String> {
    artifact
        .programs
        .iter()
        .find(|program| program.target == target.id)
        .ok_or_else(|| format!("{} is not prepared; build first", target.id))
}

fn instruction_target(target: &BenchmarkTarget) -> bool {
    matches!(
        target.runner.as_str(),
        "cargo-instructions" | "cargo-callgrind" | "dotnet-callgrind"
    )
}

fn metric(target: &BenchmarkTarget, case: &str) -> Metric {
    target
        .case_metrics
        .get(case)
        .copied()
        .unwrap_or(target.metric)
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
        })
        .collect();
    for bound in &target.bounds {
        if within_cases(&bound.case, cases)
            && !samples
                .iter()
                .any(|sample| sample.id == bound.case && sample.metric == bound.metric)
        {
            samples.push(Sample {
                id: bound.case.clone(),
                metric: bound.metric,
                values: Vec::new(),
                absolute_limit: bound.maximum,
                minimum_limit: bound.minimum,
                inconclusive: Some(reason.into()),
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
            (sample.id == *case
                || !target.limits.contains_key(*case)
                    && !target.minimums.contains_key(*case)
                    && sample.id.starts_with(&format!("{case}.")))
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
        } else {
            destination.push(sample);
        }
    }
}

fn apply_limits(target: &BenchmarkTarget, samples: &mut [Sample]) {
    for sample in samples {
        if sample.metric == metric(target, &sample.id) {
            sample.absolute_limit = target.limits.get(&sample.id).copied();
            sample.minimum_limit = target.minimums.get(&sample.id).copied();
        }
        if let Some(bound) = target
            .bounds
            .iter()
            .find(|bound| bound.case == sample.id && bound.metric == sample.metric)
        {
            sample.minimum_limit = bound.minimum.or(sample.minimum_limit);
            sample.absolute_limit = bound.maximum.or(sample.absolute_limit);
        }
    }
}

#[cfg(test)]
fn target_sample_json(
    target: &BenchmarkTarget,
    paths: &BTreeMap<String, String>,
) -> Result<String, String> {
    let selected = target
        .samples
        .iter()
        .map(|id| {
            paths
                .get(id)
                .map(|path| (id, path))
                .ok_or_else(|| format!("missing sample {id}"))
        })
        .collect::<Result<BTreeMap<_, _>, _>>()?;
    serde_json::to_string(&selected).map_err(|e| e.to_string())
}

#[cfg(test)]
#[path = "../tests/bench/runner/mod.rs"]
mod tests;
