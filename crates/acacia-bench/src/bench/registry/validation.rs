use super::*;

pub(super) fn validate_target(
    target: &BenchmarkTarget,
    sets: &BTreeMap<String, BenchmarkSet>,
    cases: &mut BTreeSet<String>,
) -> Result<(), String> {
    validate_id("target", &target.id)?;
    if target.owner == "all" || !sets.contains_key(&target.owner) {
        return Err(format!(
            "benchmark target '{}' has unknown owner '{}'",
            target.id, target.owner
        ));
    }
    if target.runner != "cargo-test" && target.test.is_some() {
        return Err(format!(
            "{}: test target requires cargo-test runner",
            target.id
        ));
    }
    match target.runner.as_str() {
        "cargo-criterion" | "cargo-instructions" | "cargo-callgrind" | "cargo-counter" => {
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
        "cargo-test" => {
            if target.package.is_none()
                || target.filter.is_none()
                || target.bench.is_some()
                || target.example.is_some()
                || target.project.is_some()
                || target.prepare
            {
                return Err(format!(
                    "{}: invalid libtest workload declaration",
                    target.id
                ));
            }
        }
        "cargo-example" => {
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
        "dotnet-callgrind" | "dotnet-example" => {
            if target.project.is_none()
                || (target.runner == "dotnet-callgrind") != target.filter.is_some()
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
        "ci-backends" => {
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
        "bundle-size" => {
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
        other => {
            return Err(format!(
                "benchmark target '{}' has unknown runner '{other}'",
                target.id
            ));
        }
    }
    require_known("samples", &target.id, &target.samples, &SAMPLE_IDS)?;
    if !matches!(
        target.runner.as_str(),
        "bundle-size"
            | "cargo-test"
            | "ci-backends"
            | "cargo-example"
            | "cargo-instructions"
            | "cargo-callgrind"
            | "cargo-counter"
            | "dotnet-example"
    ) {
        require_nonempty_known("samples", &target.id, &target.samples, &SAMPLE_IDS)?;
    }
    require_known(
        "fixtures",
        &target.id,
        &target.fixtures,
        &[
            "wasm-bindgen",
            "import-worker",
            "play-child",
            "pulseaudio",
            "pipewire",
        ],
    )?;
    if target.prepare
        && !matches!(
            target.runner.as_str(),
            "cargo-example"
                | "cargo-instructions"
                | "cargo-callgrind"
                | "cargo-criterion"
                | "cargo-counter"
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
        &CAPABILITIES,
    )?;
    if target.cases.is_empty() {
        return Err(format!("benchmark target '{}' has no cases", target.id));
    }
    for (case, limit) in target.limits.iter().chain(&target.minimums) {
        if !target.cases.contains(case) || !limit.is_finite() || *limit < 0.0 {
            return Err(format!("{}: invalid absolute limit for {case}", target.id));
        }
    }
    if target
        .minimums
        .iter()
        .any(|(case, min)| target.limits.get(case).is_some_and(|max| min > max))
    {
        return Err(format!("{}: minimum exceeds maximum", target.id));
    }
    for case in target.case_metrics.keys() {
        if !target.cases.contains(case) {
            return Err(format!("{}: metric for unknown case {case}", target.id));
        }
    }
    let mut declared_bounds = BTreeSet::new();
    for bound in &target.bounds {
        let primary = target
            .case_metrics
            .get(&bound.case)
            .copied()
            .unwrap_or(target.metric);
        let (primary_minimum, primary_maximum) = if bound.metric == primary {
            (
                target.minimums.get(&bound.case).copied(),
                target.limits.get(&bound.case).copied(),
            )
        } else {
            (None, None)
        };
        let minimum = bound.minimum.or(primary_minimum);
        let maximum = bound.maximum.or(primary_maximum);
        if !target
            .cases
            .iter()
            .any(|case| bound.case == *case || bound.case.starts_with(&format!("{case}.")))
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

pub(super) fn require_exact_values(
    label: &str,
    actual: &[String],
    expected: &[&str],
) -> Result<(), String> {
    if actual.len() != expected.len() {
        return Err(format!(
            "benchmark registry {label} do not match the supported values"
        ));
    }
    let actual = actual.iter().map(String::as_str).collect::<BTreeSet<_>>();
    let expected = expected.iter().copied().collect::<BTreeSet<_>>();
    if actual != expected {
        return Err(format!(
            "benchmark registry {label} do not match the supported values"
        ));
    }
    Ok(())
}

pub(super) fn require_nonempty_known(
    label: &str,
    target: &str,
    values: &[String],
    known: &[&str],
) -> Result<(), String> {
    if values.is_empty() {
        return Err(format!("benchmark target '{target}' has no {label}"));
    }
    require_known(label, target, values, known)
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
