use std::path::Path;

use acacia_dev_support::cargo_target::CargoTestTarget;

use super::BreadthPolicyError;
use crate::rows::valid_step_id;

const HEADER: &str = "kind\tstep_id\tname\tpackage\targs\ttargets\ttimeout\tfixture\tcapability";
const POLICY_PATH: &str = "crates/acacia-dev-catalog/src/rows/breadth/policy.tsv";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Fixture {
    None,
    ImportWorker,
    ImportWorkerAndPlayChild,
    ImportWorkerAndManagedEditor,
    ImportWorkerPlayChildAndManagedEditor,
    PlayChildOnly,
    SiblingImportWorker,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Capability {
    None,
    DotnetToolchain,
    GpuAdapter,
    AudioOutputDevice,
    MetalToolchain,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Target {
    pub(super) key: &'static str,
    pub(super) target: CargoTestTarget,
    pub(super) lib_runner: Option<&'static str>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct StepPolicy {
    pub(super) step_id: &'static str,
    pub(super) name: Option<&'static str>,
    pub(super) package: &'static str,
    pub(super) args: Vec<&'static str>,
    pub(super) targets: Vec<Target>,
    pub(super) timeout: u64,
    pub(super) fixture: Fixture,
    pub(super) capability: Capability,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct DefaultPolicy {
    pub(super) package: &'static str,
    pub(super) args: Option<Vec<&'static str>>,
    pub(super) timeout: u64,
    pub(super) fixture: Fixture,
    pub(super) capability: Capability,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Catalog {
    pub(super) explicit: Vec<StepPolicy>,
    pub(super) variants: Vec<StepPolicy>,
    pub(super) defaults: Vec<DefaultPolicy>,
}

pub(super) fn load(root: &Path) -> Result<Catalog, crate::rows::RowsError> {
    let path = root.join(POLICY_PATH);
    let source = std::fs::read_to_string(&path).map_err(|source| crate::rows::RowsError::ReadBreadthPolicy {
        path: path.clone(),
        source,
    })?;
    parse(Box::leak(source.into_boxed_str())).map_err(crate::rows::RowsError::from)
}

pub(super) fn parse(source: &'static str) -> Result<Catalog, BreadthPolicyError> {
    if !source.ends_with('\n') {
        return Err(BreadthPolicyError::MissingTrailingNewline);
    }
    let mut lines = source.lines();
    if lines.next() != Some(HEADER) {
        return Err(BreadthPolicyError::InvalidHeader);
    }
    let mut catalog = Catalog::default();
    for (offset, line) in lines.enumerate() {
        let line_number = offset + 2;
        if line.is_empty() || line.trim() != line {
            return Err(BreadthPolicyError::MalformedLine { line: line_number });
        }
        let fields = line.split('\t').collect::<Vec<_>>();
        if fields.len() != 9 {
            return Err(BreadthPolicyError::FieldCount { line: line_number });
        }
        parse_row(&mut catalog, line_number, &fields)?;
    }
    Ok(catalog)
}

fn parse_row(catalog: &mut Catalog, line_number: usize, fields: &[&'static str]) -> Result<(), BreadthPolicyError> {
    let package = fields[3];
    if !valid_package(package) {
        return Err(BreadthPolicyError::InvalidPackage {
            line: line_number,
            package: package.to_owned(),
        });
    }
    let timeout = fields[6]
        .parse::<u64>()
        .map_err(|source| BreadthPolicyError::InvalidTimeout {
            line: line_number,
            value: fields[6].to_owned(),
            source,
        })?;
    if !(30..=1800).contains(&timeout) {
        return Err(BreadthPolicyError::TimeoutOutOfRange { line: line_number });
    }
    let fixture = parse_fixture(line_number, fields[7])?;
    let capability = parse_capability(line_number, fields[8])?;
    match fields[0] {
        "explicit" => catalog.explicit.push(StepPolicy {
            step_id: parse_step_id(line_number, fields[1])?,
            name: Some(parse_name(line_number, fields[2])?),
            package,
            args: parse_args(line_number, package, fields[4])?,
            targets: parse_targets(line_number, fields[5])?,
            timeout,
            fixture,
            capability,
        }),
        "variant" => {
            require_marker(line_number, "name", fields[2])?;
            require_marker(line_number, "targets", fields[5])?;
            catalog.variants.push(StepPolicy {
                step_id: parse_step_id(line_number, fields[1])?,
                name: None,
                package,
                args: parse_args(line_number, package, fields[4])?,
                targets: Vec::new(),
                timeout,
                fixture,
                capability,
            });
        }
        "default" => {
            require_marker(line_number, "step ID", fields[1])?;
            require_marker(line_number, "name", fields[2])?;
            require_marker(line_number, "targets", fields[5])?;
            let args = (fields[4] != "-")
                .then(|| parse_args(line_number, package, fields[4]))
                .transpose()?;
            catalog.defaults.push(DefaultPolicy {
                package,
                args,
                timeout,
                fixture,
                capability,
            });
        }
        kind => {
            return Err(BreadthPolicyError::UnknownKind {
                line: line_number,
                kind: kind.to_owned(),
            });
        }
    }
    Ok(())
}

fn parse_step_id(line_number: usize, value: &'static str) -> Result<&'static str, BreadthPolicyError> {
    if !valid_step_id(value) || !value.starts_with("breadth.") || value.ends_with('.') {
        return Err(BreadthPolicyError::InvalidStepId {
            line: line_number,
            step_id: value.to_owned(),
        });
    }
    Ok(value)
}

fn parse_name(line_number: usize, value: &'static str) -> Result<&'static str, BreadthPolicyError> {
    if value.is_empty() || value == "-" || value.contains('|') || value.contains(';') {
        return Err(BreadthPolicyError::InvalidDisplayName { line: line_number });
    }
    Ok(value)
}

fn require_marker(line_number: usize, field: &'static str, value: &str) -> Result<(), BreadthPolicyError> {
    if value != "-" {
        return Err(BreadthPolicyError::ExpectedDerivedMarker {
            line: line_number,
            field,
        });
    }
    Ok(())
}

fn parse_args(line_number: usize, package: &str, value: &'static str) -> Result<Vec<&'static str>, BreadthPolicyError> {
    let args = value.split('|').collect::<Vec<_>>();
    if args.iter().any(|argument| argument.is_empty()) || args.first() != Some(&"test") {
        return Err(BreadthPolicyError::NoncanonicalCargoArgs { line: line_number });
    }
    let package_pairs = args
        .windows(2)
        .filter(|pair| pair[0] == "-p" && pair[1] == package)
        .count();
    if package_pairs != 1 || args.iter().filter(|arg| **arg == "-p").count() != 1 {
        return Err(BreadthPolicyError::PackageSelectionCount {
            line: line_number,
            package: package.to_owned(),
        });
    }
    Ok(args)
}

fn parse_targets(line_number: usize, value: &'static str) -> Result<Vec<Target>, BreadthPolicyError> {
    if value == "-" || value.is_empty() {
        return Err(BreadthPolicyError::MissingExplicitTargets { line: line_number });
    }
    let targets = value
        .split(',')
        .map(|target| parse_target(line_number, target))
        .collect::<Result<Vec<_>, _>>()?;
    if targets.windows(2).any(|pair| pair[0].key >= pair[1].key) {
        return Err(BreadthPolicyError::UnsortedTargets { line: line_number });
    }
    Ok(targets)
}

fn parse_target(line_number: usize, value: &'static str) -> Result<Target, BreadthPolicyError> {
    if value == "lib" {
        return Ok(Target {
            key: value,
            target: CargoTestTarget::Lib,
            lib_runner: None,
        });
    }
    let Some((kind, name)) = value.split_once(':') else {
        return Err(BreadthPolicyError::InvalidTarget {
            line: line_number,
            value: value.to_owned(),
        });
    };
    if !valid_target_name(name) {
        return Err(BreadthPolicyError::InvalidTargetName {
            line: line_number,
            name: name.to_owned(),
        });
    }
    let (key, target, lib_runner) = match kind {
        "lib" => ("lib", CargoTestTarget::Lib, Some(name)),
        "doc" => (value, CargoTestTarget::DocTests(name), None),
        "bin" => (value, CargoTestTarget::Bin(name), None),
        "test" => (value, CargoTestTarget::IntegrationTest(name), None),
        _ => {
            return Err(BreadthPolicyError::UnknownTargetKind {
                line: line_number,
                kind: kind.to_owned(),
            });
        }
    };
    Ok(Target {
        key,
        target,
        lib_runner,
    })
}

fn parse_fixture(line_number: usize, value: &str) -> Result<Fixture, BreadthPolicyError> {
    match value {
        "none" => Ok(Fixture::None),
        "import-worker" => Ok(Fixture::ImportWorker),
        "import-worker-play-child" => Ok(Fixture::ImportWorkerAndPlayChild),
        "import-worker-managed-editor" => Ok(Fixture::ImportWorkerAndManagedEditor),
        "import-worker-play-child-managed-editor" => Ok(Fixture::ImportWorkerPlayChildAndManagedEditor),
        "play-child" => Ok(Fixture::PlayChildOnly),
        "sibling-import-worker" => Ok(Fixture::SiblingImportWorker),
        _ => Err(BreadthPolicyError::UnknownFixture {
            line: line_number,
            fixture: value.to_owned(),
        }),
    }
}

fn parse_capability(line_number: usize, value: &str) -> Result<Capability, BreadthPolicyError> {
    match value {
        "none" => Ok(Capability::None),
        "gpu-adapter" => Ok(Capability::GpuAdapter),
        "audio-output-device" => Ok(Capability::AudioOutputDevice),
        "metal-toolchain" => Ok(Capability::MetalToolchain),
        "dotnet-toolchain" => Ok(Capability::DotnetToolchain),
        _ => Err(BreadthPolicyError::UnknownCapability {
            line: line_number,
            capability: value.to_owned(),
        }),
    }
}

pub(super) fn valid_package(value: &str) -> bool {
    (value == "acacia" || value.strip_prefix("acacia-").is_some_and(|suffix| !suffix.is_empty()))
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn valid_target_name(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_".contains(&byte))
}
