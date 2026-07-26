use serde_json::{json, Value};

mod libtest;

use self::libtest::qualify_libtest;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct StepId(&'static str);

impl StepId {
    pub(crate) const fn new(value: &'static str) -> Self {
        Self(value)
    }

    pub(crate) const fn as_str(self) -> &'static str {
        self.0
    }

    pub(crate) fn is_valid(self) -> bool {
        !self.0.is_empty()
            && self.0.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || b".-_".contains(&byte)
            })
            && self
                .0
                .bytes()
                .next()
                .is_some_and(|byte| byte.is_ascii_lowercase())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CargoTestTarget {
    Default,
    Lib,
    Bin(&'static str),
    IntegrationTest(&'static str),
}

impl CargoTestTarget {
    fn descriptor(self) -> String {
        match self {
            Self::Default => "default".to_string(),
            Self::Lib => "lib".to_string(),
            Self::Bin(name) => format!("bin:{name}"),
            Self::IntegrationTest(name) => format!("test:{name}"),
        }
    }

    fn to_json(self) -> Value {
        match self {
            Self::Default => json!({ "kind": "default" }),
            Self::Lib => json!({ "kind": "lib" }),
            Self::Bin(name) => json!({ "kind": "bin", "name": name }),
            Self::IntegrationTest(name) => json!({ "kind": "integration-test", "name": name }),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct LibtestTarget {
    pub(crate) package: &'static str,
    pub(crate) target: CargoTestTarget,
    pub(crate) filter: Option<&'static str>,
    pub(crate) required_tests: Vec<&'static str>,
    pub(crate) minimum_executed: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CustomHarness {
    pub(crate) success_marker: &'static str,
    pub(crate) count_prefix: &'static str,
    pub(crate) minimum_count: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct RequiredCapability {
    pub(crate) capability: &'static str,
    pub(crate) oracle: Box<EvidencePolicy>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum EvidencePolicy {
    MaintenanceCommand,
    CompileOnly,
    LibtestTarget(LibtestTarget),
    CustomHarness(CustomHarness),
    ArtifactInspection,
    RequiredCapability(RequiredCapability),
}

impl EvidencePolicy {
    pub(crate) fn libtest(
        package: &'static str,
        target: CargoTestTarget,
        filter: Option<&'static str>,
        required_tests: Vec<&'static str>,
        minimum_executed: usize,
    ) -> Self {
        Self::LibtestTarget(LibtestTarget {
            package,
            target,
            filter,
            required_tests,
            minimum_executed,
        })
    }

    pub(crate) fn custom_harness(
        success_marker: &'static str,
        count_prefix: &'static str,
        minimum_count: usize,
    ) -> Self {
        Self::CustomHarness(CustomHarness {
            success_marker,
            count_prefix,
            minimum_count,
        })
    }

    pub(crate) fn required_libtest(
        capability: &'static str,
        package: &'static str,
        target: CargoTestTarget,
        filter: Option<&'static str>,
        required_tests: Vec<&'static str>,
        minimum_executed: usize,
    ) -> Self {
        Self::RequiredCapability(RequiredCapability {
            capability,
            oracle: Box::new(Self::LibtestTarget(LibtestTarget {
                package,
                target,
                filter,
                required_tests,
                minimum_executed,
            })),
        })
    }

    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::MaintenanceCommand => "maintenance-command",
            Self::CompileOnly => "compile-only",
            Self::LibtestTarget(_) => "libtest-target",
            Self::CustomHarness(_) => "custom-harness",
            Self::ArtifactInspection => "artifact-inspection",
            Self::RequiredCapability(_) => "required-capability",
        }
    }

    pub(crate) fn required_capability(&self) -> Option<&'static str> {
        match self {
            Self::RequiredCapability(required) => Some(required.capability),
            _ => None,
        }
    }

    pub(crate) fn descriptor(&self) -> String {
        match self {
            Self::MaintenanceCommand | Self::CompileOnly | Self::ArtifactInspection => {
                self.kind().to_string()
            }
            Self::LibtestTarget(target) => {
                format!("libtest-target:{}", target.descriptor())
            }
            Self::CustomHarness(harness) => format!(
                "custom-harness:success={:?}:count-prefix={:?}:minimum={}",
                harness.success_marker, harness.count_prefix, harness.minimum_count
            ),
            Self::RequiredCapability(required) => format!(
                "required-capability:{}:{}",
                required.capability,
                required.oracle.descriptor()
            ),
        }
    }

    pub(crate) fn to_json(&self) -> Value {
        match self {
            Self::MaintenanceCommand | Self::CompileOnly | Self::ArtifactInspection => {
                json!({ "kind": self.kind() })
            }
            Self::LibtestTarget(target) => target.to_json(),
            Self::CustomHarness(harness) => custom_harness_json(harness),
            Self::RequiredCapability(required) => json!({
                "kind": self.kind(),
                "capability": required.capability,
                "oracle": required.oracle.to_json(),
            }),
        }
    }

    pub(crate) fn configuration_error(
        &self,
        program: &str,
        args: &[&str],
        produced_artifacts: usize,
        required_artifacts: usize,
    ) -> Option<String> {
        match self {
            Self::MaintenanceCommand => is_test_command(program, args)
                .then(|| "test commands cannot use maintenance-command evidence".to_string()),
            Self::CompileOnly => (!is_compile_only_command(program, args)).then(|| {
                "compile-only evidence requires cargo build/check, cargo test --no-run, or dotnet build"
                    .to_string()
            }),
            Self::LibtestTarget(target) => libtest_configuration_error(program, args, target),
            Self::CustomHarness(harness) => custom_harness_configuration_error(harness),
            Self::ArtifactInspection => {
                (produced_artifacts + required_artifacts == 0).then(|| {
                    "artifact-inspection evidence requires a declared workspace artifact"
                        .to_string()
                })
            }
            Self::RequiredCapability(required) => {
                if required.capability.is_empty() {
                    Some("required-capability evidence requires a capability name".to_string())
                } else {
                    required.oracle.configuration_error(
                        program,
                        args,
                        produced_artifacts,
                        required_artifacts,
                    )
                }
            }
        }
    }

    pub(crate) fn qualify(
        &self,
        stdout: Option<&str>,
        stderr: Option<&str>,
        produced_artifacts: usize,
        required_artifacts: usize,
    ) -> Result<String, String> {
        match self {
            Self::MaintenanceCommand => Ok("qualified by command exit contract".to_string()),
            Self::CompileOnly => Ok("qualified as compile-only; no tests claimed".to_string()),
            Self::LibtestTarget(target) => qualify_libtest(target, stdout, stderr),
            Self::CustomHarness(harness) => qualify_custom_harness(harness, stdout, stderr),
            Self::ArtifactInspection => qualify_artifacts(produced_artifacts, required_artifacts),
            Self::RequiredCapability(required) => required
                .oracle
                .qualify(stdout, stderr, produced_artifacts, required_artifacts)
                .map(|detail| format!("{} capability: {detail}", required.capability)),
        }
    }
}

impl LibtestTarget {
    fn descriptor(&self) -> String {
        format!(
            "package={}:target={}:filter={:?}:required={:?}:minimum={}",
            self.package,
            self.target.descriptor(),
            self.filter,
            self.required_tests,
            self.minimum_executed
        )
    }

    fn to_json(&self) -> Value {
        json!({
            "kind": "libtest-target",
            "package": self.package,
            "target": self.target.to_json(),
            "filter": self.filter,
            "requiredTests": self.required_tests,
            "minimumExecuted": self.minimum_executed,
        })
    }
}

fn custom_harness_json(harness: &CustomHarness) -> Value {
    json!({
        "kind": "custom-harness",
        "successMarker": harness.success_marker,
        "countPrefix": harness.count_prefix,
        "minimumCount": harness.minimum_count,
    })
}

fn is_test_command(program: &str, args: &[&str]) -> bool {
    matches!(args.first(), Some(&"test")) && matches!(program, "cargo" | "dotnet")
}

fn is_compile_only_command(program: &str, args: &[&str]) -> bool {
    match (program, args.first().copied()) {
        ("cargo", Some("build" | "check")) | ("dotnet", Some("build")) => true,
        ("cargo", Some("test")) => args.contains(&"--no-run"),
        _ => false,
    }
}

fn libtest_configuration_error(
    program: &str,
    args: &[&str],
    target: &LibtestTarget,
) -> Option<String> {
    if program != "cargo" || args.first().copied() != Some("test") {
        return Some("libtest-target evidence requires a cargo test command".to_string());
    }
    if target.minimum_executed == 0 {
        return Some("libtest-target minimum executed count must be positive".to_string());
    }
    if !has_option_value(args, "-p", target.package)
        && !has_option_value(args, "--package", target.package)
    {
        return Some(format!(
            "libtest-target package `{}` does not match the cargo command",
            target.package
        ));
    }
    let target_error = match target.target {
        CargoTestTarget::Default => ["--lib", "--bin", "--test"]
            .iter()
            .any(|flag| args.contains(flag))
            .then(|| "libtest default target conflicts with an explicit cargo target".to_string()),
        CargoTestTarget::Lib => {
            (!args.contains(&"--lib")).then(|| "libtest target requires --lib".to_string())
        }
        CargoTestTarget::Bin(name) => (!has_option_value(args, "--bin", name))
            .then(|| format!("libtest target requires --bin {name}")),
        CargoTestTarget::IntegrationTest(name) => (!has_option_value(args, "--test", name))
            .then(|| format!("libtest target requires --test {name}")),
    };
    if target_error.is_some() {
        return target_error;
    }
    if args.contains(&"--exact") {
        let Some(filter) = target.filter else {
            return Some("exact libtest execution requires an explicit policy filter".to_string());
        };
        if !target.required_tests.contains(&filter) {
            return Some(format!(
                "exact libtest filter `{filter}` must be a required discovered test"
            ));
        }
    }
    match target.filter {
        Some(filter) if !has_positional_filter(args_before_harness(args), filter) => Some(format!(
            "libtest filter `{filter}` does not match the cargo command"
        )),
        None => None,
        Some(_) => None,
    }
}

fn custom_harness_configuration_error(harness: &CustomHarness) -> Option<String> {
    if harness.success_marker.is_empty() || harness.count_prefix.is_empty() {
        Some("custom-harness evidence markers must not be empty".to_string())
    } else if harness.minimum_count == 0 {
        Some("custom-harness minimum count must be positive".to_string())
    } else {
        None
    }
}

fn has_option_value(args: &[&str], option: &str, expected: &str) -> bool {
    args.windows(2)
        .any(|pair| pair[0] == option && pair[1] == expected)
}

fn has_positional_filter(args: &[&str], expected: &str) -> bool {
    const VALUE_OPTIONS: &[&str] = &[
        "-p",
        "--package",
        "--bin",
        "--test",
        "--example",
        "--features",
        "--target",
        "--target-dir",
        "--manifest-path",
        "--profile",
        "--jobs",
        "-j",
    ];
    args.iter().enumerate().any(|(index, arg)| {
        *arg == expected && index > 0 && !VALUE_OPTIONS.contains(&args[index.saturating_sub(1)])
    })
}

fn args_before_harness<'a>(args: &'a [&str]) -> &'a [&'a str] {
    args.iter()
        .position(|arg| *arg == "--")
        .map_or(args, |index| &args[..index])
}

fn qualify_custom_harness(
    harness: &CustomHarness,
    stdout: Option<&str>,
    stderr: Option<&str>,
) -> Result<String, String> {
    let output = captured_output(stdout, stderr)?;
    match output.match_indices(harness.success_marker).count() {
        0 => {
            return Err(format!(
                "custom harness omitted success marker {:?}",
                harness.success_marker
            ))
        }
        1 => {}
        count => {
            return Err(format!(
                "custom harness emitted success marker {:?} {count} times; expected exactly once",
                harness.success_marker
            ))
        }
    }
    let count = unique_numeric_count_after(&output, harness.count_prefix)?;
    if count < harness.minimum_count {
        return Err(format!(
            "custom harness reported count {count}; required at least {}",
            harness.minimum_count
        ));
    }
    Ok(format!(
        "custom harness reported count {count} after {:?}",
        harness.count_prefix
    ))
}

fn unique_numeric_count_after(output: &str, prefix: &str) -> Result<usize, String> {
    let mut matches = output.match_indices(prefix);
    let Some((index, _)) = matches.next() else {
        return Err(format!(
            "custom harness omitted numeric count after {prefix:?}"
        ));
    };
    if matches.next().is_some() {
        return Err(format!(
            "custom harness emitted count prefix {prefix:?} more than once"
        ));
    }
    let value = output[index + prefix.len()..].trim_start();
    let digits = value
        .chars()
        .take_while(|character| character.is_ascii_digit())
        .collect::<String>();
    if digits.is_empty() {
        return Err(format!(
            "custom harness emitted a non-numeric count after {prefix:?}"
        ));
    }
    digits
        .parse()
        .map_err(|error| format!("custom harness count `{digits}` is invalid: {error}"))
}

fn qualify_artifacts(
    produced_artifacts: usize,
    required_artifacts: usize,
) -> Result<String, String> {
    let count = produced_artifacts + required_artifacts;
    if count == 0 {
        Err("artifact inspection declared no artifacts".to_string())
    } else {
        Ok(format!(
            "inspected {count} declared workspace artifact{}",
            if count == 1 { "" } else { "s" }
        ))
    }
}

pub(super) fn captured_output(
    stdout: Option<&str>,
    stderr: Option<&str>,
) -> Result<String, String> {
    let (Some(stdout), Some(stderr)) = (stdout, stderr) else {
        return Err("evidence policy requires captured stdout and stderr logs".to_string());
    };
    Ok(format!("{stdout}\n{stderr}"))
}
