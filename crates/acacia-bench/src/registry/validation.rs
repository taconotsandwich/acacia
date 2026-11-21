use super::*;

pub fn validate_target(
    target: &BenchmarkTarget,
    cases: &mut BTreeSet<String>,
) -> Result<(), String> {
    let arguments = if target.runner == Runner::Command {
        target.command.as_deref().unwrap_or_default()
    } else {
        &target.args
    };
    target
        .cases
        .arguments(arguments)
        .map_err(|error| format!("{}: {error}", target.id))?;

    validate_id("target", &target.id)?;
    if target.runner != Runner::Command
        && (target.command.is_some() || target.build.is_some() || target.source.is_some())
    {
        return Err(format!(
            "{}: build/command fields require command runner",
            target.id
        ));
    }
    for set in &target.sets {
        validate_id("set", set)?;
        if set == "all" {
            return Err(format!("{}: all membership is derived", target.id));
        }
    }
    let cargo = matches!(
        target.runner,
        Runner::CargoCriterion
            | Runner::CargoInstructions
            | Runner::CargoCallgrind
            | Runner::CargoCounter
            | Runner::CargoExample
    );
    if !cargo && !target.args.is_empty() {
        return Err(format!("{}: args requires a Cargo workload", target.id));
    }
    match target.runner {
        Runner::CargoCriterion
        | Runner::CargoInstructions
        | Runner::CargoCallgrind
        | Runner::CargoCounter => {
            if target.package.is_none()
                || target.bench.is_none()
                || target.example.is_some()
                || target.filter.is_some()
            {
                return Err(format!(
                    "cargo target '{}' has invalid runner fields",
                    target.id
                ));
            }
        }
        Runner::CargoExample => {
            if target.package.is_none()
                || target.example.is_none()
                || target.bench.is_some()
                || target.filter.is_some()
            {
                return Err(format!(
                    "example target '{}' has invalid runner fields",
                    target.id
                ));
            }
        }
        Runner::DotnetCallgrind | Runner::DotnetExample => {
            if target.project.is_none()
                || (target.runner == Runner::DotnetCallgrind) != target.filter.is_some()
                || target.package.is_some()
                || target.bench.is_some()
                || target.example.is_some()
                || !target.features.is_empty()
            {
                return Err(format!(
                    "dotnet target '{}' has invalid runner fields",
                    target.id
                ));
            }
        }
        Runner::Command => {
            if target.source.as_deref().is_none_or(str::is_empty)
                || target
                    .command
                    .as_ref()
                    .is_some_and(|args| args.iter().any(|arg| arg.contains("{root}")))
                || target
                    .command
                    .as_ref()
                    .is_none_or(|command| command.is_empty())
                || target
                    .build
                    .as_ref()
                    .is_some_and(|command| command.is_empty())
                || !target.samples.is_empty()
                || !target.fixtures.is_empty()
                || !target.features.is_empty()
                || target.package.is_some()
                || target.project.is_some()
                || target.bench.is_some()
                || target.example.is_some()
                || target.filter.is_some()
            {
                return Err(format!(
                    "{}: command runner requires source and a nonempty command, accepts an optional build, and runtime inputs must use {{output}}",
                    target.id
                ));
            }
        }
    }
    if target.prepare
        && !matches!(
            target.runner,
            Runner::CargoExample
                | Runner::CargoInstructions
                | Runner::CargoCallgrind
                | Runner::CargoCriterion
                | Runner::CargoCounter
        )
    {
        return Err(format!(
            "{}: prepare hooks require a Cargo workload",
            target.id
        ));
    }
    let mut features = BTreeSet::new();
    for feature in &target.features {
        validate_id("feature", feature)?;
        if !features.insert(feature) {
            return Err(format!(
                "benchmark target '{}' repeats feature '{feature}'",
                target.id
            ));
        }
    }
    if target.cases.is_empty() {
        return Err(format!("benchmark target '{}' has no cases", target.id));
    }
    for case in target.case_metrics.keys() {
        if !target.cases.contains(case) {
            return Err(format!("{}: metric for unknown case {case}", target.id));
        }
    }
    for metric in std::iter::once(&target.metric).chain(target.case_metrics.values()) {
        if !supports(target.runner, metric, false) {
            return Err(format!(
                "{}: runner {} cannot produce {metric:?}",
                target.id, target.runner
            ));
        }
    }
    if target
        .case_metrics
        .values()
        .any(|metric| (metric.unit() == Some("instructions")) != target.instructions())
    {
        return Err(format!(
            "{}: every case must use the same instruction collection mode",
            target.id
        ));
    }
    if target.runner == Runner::CargoCounter && target.cases.len() != 1 {
        return Err(format!(
            "{}: cargo-counter requires one case prefix",
            target.id
        ));
    }
    let timed = std::iter::once(&target.metric)
        .chain(target.case_metrics.values())
        .chain(target.bounds.iter().map(|bound| &bound.metric))
        .chain(target.required_outputs.iter().map(|output| &output.metric))
        .any(Metric::time);
    if target.timing_source == TimingSource::Workload {
        if target.quiet {
            return Err(format!(
                "{}: quiet cannot be honoured with timing_source = workload",
                target.id
            ));
        }
        if !timed {
            return Err(format!(
                "{}: timing_source = workload requires a time metric",
                target.id
            ));
        }
        if !matches!(
            target.runner,
            Runner::CargoExample | Runner::Command | Runner::DotnetExample
        ) {
            return Err(format!(
                "{}: timing_source = workload requires a measurement-protocol runner",
                target.id
            ));
        }
    }
    if target.quiet && !timed {
        return Err(format!(
            "{}: quiet requires a target that produces a time metric",
            target.id
        ));
    }
    let mut outputs = BTreeSet::new();
    for output in &target.required_outputs {
        if !supports(target.runner, &output.metric, true) {
            return Err(format!(
                "{}: unsupported required output metric {:?}",
                target.id, output.metric
            ));
        }
        validate_id("output", &output.case)?;
        if !target
            .cases
            .iter()
            .any(|parent| output.case == *parent || output.case.starts_with(&format!("{parent}.")))
            || !outputs.insert((&output.case, &output.metric))
        {
            return Err(format!(
                "{}: invalid required output {}",
                target.id, output.case
            ));
        }
    }
    let mut declared_bounds = BTreeSet::new();
    for bound in &target.bounds {
        if bound.minimum.is_none() && bound.maximum.is_none() {
            return Err(format!(
                "{}: use required_outputs for limit-less bounds",
                target.id
            ));
        }
        let minimum = bound.minimum;
        let maximum = bound.maximum;
        if !supports(target.runner, &bound.metric, true) {
            return Err(format!(
                "{}: unsupported bound metric {:?}",
                target.id, bound.metric
            ));
        }
        validate_id("bound", &bound.case)?;
        if !target
            .cases
            .iter()
            .any(|case| bound.case == *case || bound.case.starts_with(&format!("{case}.")))
            || !declared_bounds.insert((&bound.case, &bound.metric))
            || bound
                .minimum
                .into_iter()
                .chain(bound.maximum)
                .any(|value| !value.is_finite() || value < 0.0)
            || minimum.zip(maximum).is_some_and(|(min, max)| min > max)
        {
            return Err(format!(
                "{}: invalid metric bounds for {}",
                target.id, bound.case
            ));
        }
    }
    let mut local = BTreeSet::new();
    for case in &target.cases {
        validate_id("case", case)?;
        if !local.insert(case) {
            return Err(format!(
                "benchmark target '{}' repeats case '{case}'",
                target.id
            ));
        }
        if !cases.insert(case.clone()) {
            return Err(format!("benchmark case '{case}' is owned more than once"));
        }
    }
    Ok(())
}

fn supports(runner: Runner, metric: &Metric, auxiliary: bool) -> bool {
    let Some(unit) = metric.unit() else {
        return false;
    };
    match runner {
        Runner::Command => true,
        Runner::CargoInstructions | Runner::CargoCallgrind | Runner::DotnetCallgrind => {
            unit == "instructions" || auxiliary && matches!(unit, "bytes" | "count")
        }
        Runner::CargoCounter => matches!(unit, "bytes" | "count"),
        Runner::DotnetExample => unit == "ns",
        Runner::CargoCriterion | Runner::CargoExample => unit != "instructions",
    }
}

pub(super) fn collect_unique<T>(
    values: Vec<T>,
    id: impl Fn(&T) -> &String,
    kind: &str,
) -> Result<BTreeMap<String, T>, String> {
    let mut map = BTreeMap::new();
    for value in values {
        let key = id(&value).clone();
        validate_id(kind, &key)?;
        if map.insert(key.clone(), value).is_some() {
            return Err(format!("duplicate benchmark {kind} '{key}'"));
        }
    }
    Ok(map)
}

pub fn validate_id(kind: &str, value: &str) -> Result<(), String> {
    let valid = value
        .as_bytes()
        .first()
        .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_' | b'.')
        });
    if !valid {
        return Err(format!("invalid benchmark {kind} id '{value}'"));
    }
    Ok(())
}
