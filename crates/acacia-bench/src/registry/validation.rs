use super::*;

pub fn validate_target(
    target: &BenchmarkTarget,
    cases: &mut BTreeSet<String>,
) -> Result<(), String> {
    validate_id("target", &target.id)?;
    if target.runner != Runner::CiBackends && !target.ci_cases.is_empty() {
        return Err(format!(
            "{}: ci_cases requires the ci-backends runner",
            target.id
        ));
    }
    if target.runner == Runner::CiBackends && target.ci_cases.is_empty() {
        return Err(format!("{}: ci-backends requires ci_cases", target.id));
    }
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
            return Err("all membership is derived".into());
        }
    }
    match target.runner {
        Runner::CargoCriterion
        | Runner::CargoInstructions
        | Runner::CargoCallgrind
        | Runner::CargoCounter => {
            if target.package.is_none()
                || target.bench.is_none()
                || target.project.is_some()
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
                || target.project.is_none()
                || target.bench.is_some()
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
                || !target.features.is_empty()
            {
                return Err(format!(
                    "dotnet target '{}' has invalid runner fields",
                    target.id
                ));
            }
        }
        Runner::CiBackends => {
            if target.package.is_some()
                || target.bench.is_some()
                || target.project.is_some()
                || target.example.is_some()
                || !target.samples.is_empty()
                || !target.features.is_empty()
            {
                return Err("CI adapter must declare frozen CI input, not a Cargo target".into());
            }
        }
        Runner::BundleSize => {
            if target.package.is_some()
                || target.bench.is_some()
                || target.project.is_some()
                || target.filter.is_some()
                || !target.features.is_empty()
                || target
                    .capabilities
                    .iter()
                    .any(|capability| capability != "macos")
            {
                return Err(format!(
                    "bundle-size target '{}' has invalid runner fields",
                    target.id
                ));
            }
            if !target.samples.is_empty() {
                return Err(format!(
                    "bundle-size target '{}' must not declare samples; it scaffolds its own project",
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
        return Err("prepare hooks require a Cargo workload".into());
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
    for metric in std::iter::once(target.metric).chain(target.case_metrics.values().copied()) {
        if !target.runner.supports(metric) {
            return Err(format!(
                "{}: runner {} cannot produce {metric:?}",
                target.id, target.runner
            ));
        }
    }
    if target
        .counter_metrics
        .iter()
        .any(|metric| !matches!(metric, Metric::Count | Metric::Bytes))
    {
        return Err(format!(
            "{}: counter metrics must be bytes or count",
            target.id
        ));
    }
    let mut subcases = BTreeSet::new();
    for case in &target.subcases {
        validate_id("subcase", case)?;
        if !target
            .cases
            .iter()
            .any(|parent| case.starts_with(&format!("{parent}.")))
            || !subcases.insert(case)
        {
            return Err(format!("{}: invalid subcase {case}", target.id));
        }
    }
    let mut outputs = BTreeSet::new();
    for output in &target.required_outputs {
        if !target.runner.supports(output.metric)
            && !(target.instructions() && target.counter_metrics.contains(&output.metric))
        {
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
            || !outputs.insert((&output.case, format!("{:?}", output.metric)))
        {
            return Err(format!(
                "{}: invalid required output {}",
                target.id, output.case
            ));
        }
    }
    for spec in target.ci_cases.values() {
        if !matches!(spec.backend.as_str(), "container" | "kubernetes")
            || !matches!(spec.cache.as_str(), "cold-worker" | "shared-cache-worker")
        {
            return Err(format!("{}: invalid CI backend/cache", target.id));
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
        if !(target.runner.supports(bound.metric)
            || target.instructions() && target.counter_metrics.contains(&bound.metric))
        {
            return Err(format!(
                "{}: unsupported bound metric {:?}",
                target.id, bound.metric
            ));
        }
        if target.instructions()
            && bound.metric != Metric::Instructions
            && !target.counter_metrics.contains(&bound.metric)
        {
            return Err(format!(
                "{}: instruction runner cannot declare counter bounds",
                target.id
            ));
        }
        if !target
            .cases
            .iter()
            .chain(&target.subcases)
            .chain(target.required_outputs.iter().map(|output| &output.case))
            .any(|case| bound.case == *case)
            || !declared_bounds.insert((&bound.case, format!("{:?}", bound.metric)))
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
