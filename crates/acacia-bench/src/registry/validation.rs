use super::*;

pub fn validate_target(target: &BenchmarkTarget, cases: &mut BTreeSet<String>) -> Result<(), RegistryError> {
    let arguments = if target.runner == Runner::Command {
        target.command.as_deref().unwrap_or_default()
    } else {
        &target.args
    };
    target
        .cases
        .arguments(arguments)
        .map_err(|source| RegistryError::TargetCases {
            target_id: target.id.clone(),
            source,
        })?;

    validate_id("target", &target.id)?;
    if target.runner != Runner::Command
        && (target.command.is_some() || target.build.is_some() || target.source.is_some())
    {
        return Err(RegistryError::InvalidTarget(format!(
            "{}: build/command fields require command runner",
            target.id
        )));
    }
    for set in &target.sets {
        validate_id("set", set)?;
        if set == "all" {
            return Err(RegistryError::InvalidTarget(format!(
                "{}: all membership is derived",
                target.id
            )));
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
        return Err(RegistryError::InvalidTarget(format!(
            "{}: args requires a Cargo workload",
            target.id
        )));
    }
    match target.runner {
        Runner::CargoCriterion | Runner::CargoInstructions | Runner::CargoCallgrind | Runner::CargoCounter => {
            if target.package.is_none() || target.bench.is_none() || target.example.is_some() || target.filter.is_some()
            {
                return Err(RegistryError::InvalidTarget(format!(
                    "cargo target '{}' has invalid runner fields",
                    target.id
                )));
            }
        }
        Runner::CargoExample => {
            if target.package.is_none() || target.example.is_none() || target.bench.is_some() || target.filter.is_some()
            {
                return Err(RegistryError::InvalidTarget(format!(
                    "example target '{}' has invalid runner fields",
                    target.id
                )));
            }
        }
        Runner::DotnetCallgrind | Runner::DotnetExample => {
            if target.project.is_none()
                || (target.runner == Runner::DotnetCallgrind) != target.filter.is_some()
                || target.package.is_some()
                || target.bench.is_some()
                || target.example.is_some()
            {
                return Err(RegistryError::InvalidTarget(format!(
                    "dotnet target '{}' has invalid runner fields",
                    target.id
                )));
            }
        }
        Runner::Command => {
            if target.source.as_deref().is_none_or(str::is_empty)
                || target
                    .command
                    .as_ref()
                    .is_some_and(|args| args.iter().any(|arg| arg.contains("{root}")))
                || target.command.as_ref().is_none_or(|command| command.is_empty())
                || target.build.as_ref().is_some_and(|command| command.is_empty())
                || target.package.is_some()
                || target.project.is_some()
                || target.bench.is_some()
                || target.example.is_some()
                || target.filter.is_some()
            {
                return Err(RegistryError::InvalidTarget(format!(
                    "{}: command runner requires source and a nonempty command, accepts an optional build, and runtime inputs must use {{output}}",
                    target.id
                )));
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
        return Err(RegistryError::InvalidTarget(format!(
            "{}: prepare hooks require a Cargo workload",
            target.id
        )));
    }
    if target.cases.is_empty() {
        return Err(RegistryError::InvalidTarget(format!(
            "benchmark target '{}' has no cases",
            target.id
        )));
    }
    for case in target.case_metrics.keys() {
        if !target.cases.contains(case) {
            return Err(RegistryError::InvalidTarget(format!(
                "{}: metric for unknown case {case}",
                target.id
            )));
        }
    }
    for metric in std::iter::once(&target.metric).chain(target.case_metrics.values()) {
        if !supports(target, metric, false) {
            return Err(RegistryError::InvalidTarget(format!(
                "{}: runner {} cannot produce {metric:?}",
                target.id, target.runner
            )));
        }
    }
    if target
        .case_metrics
        .values()
        .any(|metric| metric.instructions() != target.instructions())
    {
        return Err(RegistryError::InvalidTarget(format!(
            "{}: every case must use the same instruction collection mode",
            target.id
        )));
    }
    if target.runner == Runner::CargoCounter && target.cases.len() != 1 {
        return Err(RegistryError::InvalidTarget(format!(
            "{}: cargo-counter requires one case prefix",
            target.id
        )));
    }
    let timed = std::iter::once(&target.metric)
        .chain(target.case_metrics.values())
        .chain(target.bounds.iter().map(|bound| &bound.metric))
        .chain(target.required_outputs.iter().map(|output| &output.metric))
        .any(Metric::time);
    if target.timing_source == TimingSource::Workload {
        if !timed {
            return Err(RegistryError::InvalidTarget(format!(
                "{}: timing_source = workload requires a time metric",
                target.id
            )));
        }
        if !matches!(
            target.runner,
            Runner::CargoExample | Runner::Command | Runner::DotnetExample
        ) {
            return Err(RegistryError::InvalidTarget(format!(
                "{}: timing_source = workload requires a measurement-protocol runner",
                target.id
            )));
        }
    }
    let mut outputs = BTreeSet::new();
    for output in &target.required_outputs {
        if !supports(target, &output.metric, true) {
            return Err(RegistryError::InvalidTarget(format!(
                "{}: unsupported required output metric {:?}",
                target.id, output.metric
            )));
        }
        validate_id("output", &output.case)?;
        if !target
            .cases
            .iter()
            .any(|parent| output.case == *parent || output.case.starts_with(&format!("{parent}.")))
            || !outputs.insert((&output.case, &output.metric))
        {
            return Err(RegistryError::InvalidTarget(format!(
                "{}: invalid required output {}",
                target.id, output.case
            )));
        }
    }
    let mut declared_bounds = BTreeSet::new();
    for bound in &target.bounds {
        if bound.minimum.is_none() && bound.maximum.is_none() {
            return Err(RegistryError::InvalidTarget(format!(
                "{}: use required_outputs for limit-less bounds",
                target.id
            )));
        }
        let minimum = bound.minimum;
        let maximum = bound.maximum;
        if !supports(target, &bound.metric, true) {
            return Err(RegistryError::InvalidTarget(format!(
                "{}: unsupported bound metric {:?}",
                target.id, bound.metric
            )));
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
            return Err(RegistryError::InvalidTarget(format!(
                "{}: invalid metric bounds for {}",
                target.id, bound.case
            )));
        }
    }
    let mut local = BTreeSet::new();
    for case in &target.cases {
        validate_id("case", case)?;
        if !local.insert(case) {
            return Err(RegistryError::InvalidTarget(format!(
                "benchmark target '{}' repeats case '{case}'",
                target.id
            )));
        }
        if !cases.insert(case.clone()) {
            return Err(RegistryError::DuplicateCaseOwnership { case: case.clone() });
        }
    }
    Ok(())
}

fn supports(target: &BenchmarkTarget, metric: &Metric, auxiliary: bool) -> bool {
    let Some(definition) = metric.definition() else {
        return false;
    };
    match target.runner {
        Runner::Command => true,
        Runner::CargoInstructions | Runner::CargoCallgrind | Runner::DotnetCallgrind => {
            metric.instructions() || auxiliary && !metric.time()
        }
        Runner::CargoCounter => {
            !metric.instructions()
                && target
                    .metrics
                    .values()
                    .any(|mapping| mapping.unit == definition.unit && !mapping.counter_fields.is_empty())
        }
        Runner::DotnetExample => metric.time(),
        Runner::CargoCriterion | Runner::CargoExample => !metric.instructions(),
    }
}

pub(super) fn collect_unique<T>(
    values: Vec<T>,
    id: impl Fn(&T) -> &String,
    kind: &str,
) -> Result<BTreeMap<String, T>, RegistryError> {
    let mut map = BTreeMap::new();
    for value in values {
        let key = id(&value).clone();
        validate_id(kind, &key)?;
        if map.insert(key.clone(), value).is_some() {
            return Err(RegistryError::DuplicateEntry {
                kind: kind.to_owned(),
                id: key,
            });
        }
    }
    Ok(map)
}

pub fn validate_id(kind: &str, value: &str) -> Result<(), RegistryError> {
    let valid = value
        .as_bytes()
        .first()
        .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_' | b'.'));
    if !valid {
        return Err(RegistryError::InvalidId {
            kind: kind.to_owned(),
            value: value.to_owned(),
        });
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/registry/validation.rs"]
mod tests;
