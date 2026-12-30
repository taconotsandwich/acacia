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
        return Err(TargetValidationError::CommandFieldsRequireCommandRunner {
            target_id: target.id.clone(),
        }
        .into());
    }
    if target.runner != Runner::ProjectTest && (target.test_tag.is_some() || !target.test_ids.is_empty()) {
        return Err(TargetValidationError::ProjectTestFieldsRequireProjectTestRunner {
            target_id: target.id.clone(),
        }
        .into());
    }
    for set in &target.sets {
        validate_id("set", set)?;
        if DERIVED_SETS.contains(&set.as_str()) {
            return Err(TargetValidationError::DerivedSet {
                target_id: target.id.clone(),
                set: set.clone(),
            }
            .into());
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
        return Err(TargetValidationError::ArgsRequireCargoWorkload {
            target_id: target.id.clone(),
        }
        .into());
    }
    match target.runner {
        Runner::CargoCriterion | Runner::CargoInstructions | Runner::CargoCallgrind | Runner::CargoCounter => {
            if target.package.is_none() || target.bench.is_none() || target.example.is_some() || target.filter.is_some()
            {
                return Err(TargetValidationError::InvalidRunnerFields {
                    kind: "cargo",
                    target_id: target.id.clone(),
                }
                .into());
            }
        }
        Runner::CargoExample => {
            if target.package.is_none() || target.example.is_none() || target.bench.is_some() || target.filter.is_some()
            {
                return Err(TargetValidationError::InvalidRunnerFields {
                    kind: "example",
                    target_id: target.id.clone(),
                }
                .into());
            }
        }
        Runner::DotnetCallgrind | Runner::DotnetExample => {
            if target.project.is_none()
                || (target.runner == Runner::DotnetCallgrind) != target.filter.is_some()
                || target.package.is_some()
                || target.bench.is_some()
                || target.example.is_some()
            {
                return Err(TargetValidationError::InvalidRunnerFields {
                    kind: "dotnet",
                    target_id: target.id.clone(),
                }
                .into());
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
                return Err(TargetValidationError::InvalidCommandRunner {
                    target_id: target.id.clone(),
                }
                .into());
            }
        }
        Runner::ProjectTest => {
            if target
                .project
                .as_deref()
                .is_none_or(|project| project.trim().is_empty())
                || target.package.is_some()
                || target.bench.is_some()
                || target.example.is_some()
                || target.filter.is_some()
                || target.test_tag.as_deref().is_some_and(|tag| tag.trim().is_empty())
                || target.test_ids.iter().any(|id| id.trim().is_empty())
            {
                return Err(TargetValidationError::InvalidProjectTestRunner {
                    target_id: target.id.clone(),
                }
                .into());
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
        return Err(TargetValidationError::PrepareRequiresCargoWorkload {
            target_id: target.id.clone(),
        }
        .into());
    }
    if target.cases.is_empty() {
        return Err(TargetValidationError::EmptyCases {
            target_id: target.id.clone(),
        }
        .into());
    }
    for case in target.case_metrics.keys() {
        if !target.cases.contains(case) {
            return Err(TargetValidationError::UnknownCaseMetric {
                target_id: target.id.clone(),
                case: case.clone(),
            }
            .into());
        }
    }
    for metric in std::iter::once(&target.metric).chain(target.case_metrics.values()) {
        if !supports(target, metric, false) {
            return Err(TargetValidationError::UnsupportedMetric {
                target_id: target.id.clone(),
                runner: target.runner,
                metric: metric.clone(),
            }
            .into());
        }
    }
    if target
        .case_metrics
        .values()
        .any(|metric| metric.instructions() != target.instructions())
    {
        return Err(TargetValidationError::MixedInstructionModes {
            target_id: target.id.clone(),
        }
        .into());
    }
    if target.runner == Runner::CargoCounter && target.cases.len() != 1 {
        return Err(TargetValidationError::CounterRequiresSingleCase {
            target_id: target.id.clone(),
        }
        .into());
    }
    let timed = std::iter::once(&target.metric)
        .chain(target.case_metrics.values())
        .chain(target.bounds.iter().map(|bound| &bound.metric))
        .chain(target.required_outputs.iter().map(|output| &output.metric))
        .any(Metric::time);
    if target.timing_source == TimingSource::Workload {
        if !timed {
            return Err(TargetValidationError::WorkloadTimingRequiresTimeMetric {
                target_id: target.id.clone(),
            }
            .into());
        }
        if !matches!(
            target.runner,
            Runner::CargoExample | Runner::Command | Runner::DotnetExample | Runner::ProjectTest
        ) {
            return Err(TargetValidationError::WorkloadTimingRequiresMeasurementRunner {
                target_id: target.id.clone(),
            }
            .into());
        }
    }
    let mut outputs = BTreeSet::new();
    for output in &target.required_outputs {
        if !supports(target, &output.metric, true) {
            return Err(TargetValidationError::UnsupportedRequiredOutputMetric {
                target_id: target.id.clone(),
                metric: output.metric.clone(),
            }
            .into());
        }
        validate_id("output", &output.case)?;
        if !target
            .cases
            .iter()
            .any(|parent| output.case == *parent || output.case.starts_with(&format!("{parent}.")))
            || !outputs.insert((&output.case, &output.metric))
        {
            return Err(TargetValidationError::InvalidRequiredOutput {
                target_id: target.id.clone(),
                case: output.case.clone(),
            }
            .into());
        }
    }
    let mut declared_bounds = BTreeSet::new();
    for bound in &target.bounds {
        if bound.minimum.is_none() && bound.maximum.is_none() {
            return Err(TargetValidationError::LimitlessBound {
                target_id: target.id.clone(),
            }
            .into());
        }
        let minimum = bound.minimum;
        let maximum = bound.maximum;
        if !supports(target, &bound.metric, true) {
            return Err(TargetValidationError::UnsupportedBoundMetric {
                target_id: target.id.clone(),
                metric: bound.metric.clone(),
            }
            .into());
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
            return Err(TargetValidationError::InvalidMetricBounds {
                target_id: target.id.clone(),
                case: bound.case.clone(),
            }
            .into());
        }
    }
    let mut local = BTreeSet::new();
    for case in &target.cases {
        validate_id("case", case)?;
        if !local.insert(case) {
            return Err(TargetValidationError::DuplicateTargetCase {
                target_id: target.id.clone(),
                case: case.clone(),
            }
            .into());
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
        Runner::CargoCriterion | Runner::CargoExample | Runner::ProjectTest => !metric.instructions(),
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
