use super::*;

pub(super) fn validate_target(
    target: &BenchmarkTarget,
    cases: &mut BTreeSet<String>,
) -> Result<(), String> {
    validate_id("target", &target.id)?;
    if target.runner != Runner::Command && (target.command.is_some() || target.build.is_some()) {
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
            if target
                .command
                .as_ref()
                .is_none_or(|command| command.is_empty())
                || target
                    .build
                    .as_ref()
                    .is_none_or(|command| command.is_empty())
            {
                return Err(format!(
                    "{}: command runner requires build and command arrays",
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
    require_known(
        "capabilities",
        &target.id,
        &target.capabilities,
        CAPABILITIES,
    )?;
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
    let mut declared_bounds = BTreeSet::new();
    for bound in &target.bounds {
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

pub(crate) fn validate_id(kind: &str, value: &str) -> Result<(), String> {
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

pub(super) fn require_known(
    label: &str,
    target: &str,
    values: &[String],
    known: &[&str],
) -> Result<(), String> {
    let mut unique = BTreeSet::new();
    for value in values {
        if !known.contains(&value.as_str()) {
            return Err(format!(
                "benchmark target '{target}' has unknown {label} value '{value}'"
            ));
        }
        if !unique.insert(value) {
            return Err(format!(
                "benchmark target '{target}' repeats {label} value '{value}'"
            ));
        }
    }
    Ok(())
}
