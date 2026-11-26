use std::path::Path;

use acacia_dev_support::cargo_target::CargoTestTarget;

use crate::rows::valid_step_id;

const HEADER: &str = "kind\tstep_id\tname\tpackage\targs\ttargets\ttimeout\tfixture\tcapability";
const POLICY_PATH: &str = "crates/acacia-dev-catalog/src/rows/breadth/policy.tsv";

/// Rows printed without a runner kind, so the step runner's zero-test guard
/// does not judge them.
pub const ROWS_WITHOUT_TESTS: &[&str] = &[
    // The package only builds a native script plugin and defines no tests.
    "breadth.acacia-acceptance-native-script-probe",
    // The dependency-free audio plugin SDK defines no tests: acacia-bindgen's
    // audio_processor_abi checks its layouts against the C header, and
    // acacia-audio's processor tests register and load plugins through it.
    "breadth.acacia-audio-plugin-api",
    // Named GPU steps own every current test of the viewport target, so the
    // row skips them all. It still runs a test that no step owns.
    "breadth.acacia-editor-app.viewport",
    // The package only embeds editor assets and defines no tests.
    "breadth.acacia-package-editor-fixture",
    // These package editors hold no code yet: their World View lines still
    // live in acacia-editor-host.
    "breadth.acacia-navigation2d-editor",
    "breadth.acacia-navigation3d-editor",
    "breadth.acacia-physics2d-editor",
    "breadth.acacia-tilemap2d-editor",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Fixture {
    None,
    ImportWorker,
    ImportWorkerAndPlayChild,
    ImportWorkerAndManagedEditor,
    ImportWorkerPlayChildAndManagedEditor,
    PlayChildOnly,
    SiblingImportWorker,
    AcceptanceExecutables,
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

pub(super) fn load(root: &Path) -> Result<Catalog, String> {
    let path = root.join(POLICY_PATH);
    let source = std::fs::read_to_string(&path)
        .map_err(|error| format!("read breadth policy {}: {error}", path.display()))?;
    parse(Box::leak(source.into_boxed_str()))
}

pub(super) fn parse(source: &'static str) -> Result<Catalog, String> {
    if !source.ends_with('\n') {
        return Err("breadth policy must end with one newline".to_owned());
    }
    let mut lines = source.lines();
    if lines.next() != Some(HEADER) {
        return Err("breadth policy must start with the exact schema header".to_owned());
    }
    let mut catalog = Catalog::default();
    for (offset, line) in lines.enumerate() {
        let line_number = offset + 2;
        if line.is_empty() || line.trim() != line {
            return Err(format!(
                "breadth policy line {line_number} must be nonempty with no surrounding whitespace"
            ));
        }
        let fields = line.split('\t').collect::<Vec<_>>();
        if fields.len() != 9 {
            return Err(format!(
                "breadth policy line {line_number} must contain exactly 9 tab-separated fields"
            ));
        }
        parse_row(&mut catalog, line_number, &fields)?;
    }
    Ok(catalog)
}

fn parse_row(
    catalog: &mut Catalog,
    line_number: usize,
    fields: &[&'static str],
) -> Result<(), String> {
    let package = fields[3];
    if !valid_package(package) {
        return Err(format!(
            "breadth policy line {line_number} has invalid package `{package}`"
        ));
    }
    let timeout = fields[6].parse::<u64>().map_err(|_| {
        format!(
            "breadth policy line {line_number} has invalid timeout `{}`",
            fields[6]
        )
    })?;
    if !(30..=1800).contains(&timeout) {
        return Err(format!(
            "breadth policy line {line_number} timeout must be between 30 and 1800 seconds"
        ));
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
            return Err(format!(
                "breadth policy line {line_number} has unknown kind `{kind}`"
            ));
        }
    }
    Ok(())
}

fn parse_step_id(line_number: usize, value: &'static str) -> Result<&'static str, String> {
    if !valid_step_id(value) || !value.starts_with("breadth.") || value.ends_with('.') {
        return Err(format!(
            "breadth policy line {line_number} has invalid step ID `{value}`"
        ));
    }
    Ok(value)
}

fn parse_name(line_number: usize, value: &'static str) -> Result<&'static str, String> {
    if value.is_empty() || value == "-" || value.contains('|') || value.contains(';') {
        return Err(format!(
            "breadth policy line {line_number} has invalid display name"
        ));
    }
    Ok(value)
}

fn require_marker(line_number: usize, field: &str, value: &str) -> Result<(), String> {
    if value != "-" {
        return Err(format!(
            "breadth policy line {line_number} {field} must be derived"
        ));
    }
    Ok(())
}

fn parse_args(
    line_number: usize,
    package: &str,
    value: &'static str,
) -> Result<Vec<&'static str>, String> {
    let args = value.split('|').collect::<Vec<_>>();
    if args.iter().any(|argument| argument.is_empty()) || args.first() != Some(&"test") {
        return Err(format!(
            "breadth policy line {line_number} has noncanonical Cargo arguments"
        ));
    }
    let package_pairs = args
        .windows(2)
        .filter(|pair| pair[0] == "-p" && pair[1] == package)
        .count();
    if package_pairs != 1 || args.iter().filter(|arg| **arg == "-p").count() != 1 {
        return Err(format!(
            "breadth policy line {line_number} must select package `{package}` exactly once"
        ));
    }
    Ok(args)
}

fn parse_targets(line_number: usize, value: &'static str) -> Result<Vec<Target>, String> {
    if value == "-" || value.is_empty() {
        return Err(format!(
            "breadth policy line {line_number} explicit targets must be declared"
        ));
    }
    let targets = value
        .split(',')
        .map(|target| parse_target(line_number, target))
        .collect::<Result<Vec<_>, _>>()?;
    if targets.windows(2).any(|pair| pair[0].key >= pair[1].key) {
        return Err(format!(
            "breadth policy line {line_number} targets must be strictly sorted and unique"
        ));
    }
    Ok(targets)
}

fn parse_target(line_number: usize, value: &'static str) -> Result<Target, String> {
    if value == "lib" {
        return Ok(Target {
            key: value,
            target: CargoTestTarget::Lib,
            lib_runner: None,
        });
    }
    let Some((kind, name)) = value.split_once(':') else {
        return Err(format!(
            "breadth policy line {line_number} has invalid target `{value}`"
        ));
    };
    if !valid_target_name(name) {
        return Err(format!(
            "breadth policy line {line_number} has invalid target name `{name}`"
        ));
    }
    let (key, target, lib_runner) = match kind {
        "lib" => ("lib", CargoTestTarget::Lib, Some(name)),
        "doc" => (value, CargoTestTarget::DocTests(name), None),
        "bin" => (value, CargoTestTarget::Bin(name), None),
        "test" => (value, CargoTestTarget::IntegrationTest(name), None),
        _ => {
            return Err(format!(
                "breadth policy line {line_number} has unknown target kind `{kind}`"
            ));
        }
    };
    Ok(Target {
        key,
        target,
        lib_runner,
    })
}

fn parse_fixture(line_number: usize, value: &str) -> Result<Fixture, String> {
    match value {
        "none" => Ok(Fixture::None),
        "import-worker" => Ok(Fixture::ImportWorker),
        "import-worker-play-child" => Ok(Fixture::ImportWorkerAndPlayChild),
        "import-worker-managed-editor" => Ok(Fixture::ImportWorkerAndManagedEditor),
        "import-worker-play-child-managed-editor" => {
            Ok(Fixture::ImportWorkerPlayChildAndManagedEditor)
        }
        "play-child" => Ok(Fixture::PlayChildOnly),
        "sibling-import-worker" => Ok(Fixture::SiblingImportWorker),
        "acceptance-executables" => Ok(Fixture::AcceptanceExecutables),
        _ => Err(format!(
            "breadth policy line {line_number} has unknown fixture `{value}`"
        )),
    }
}

fn parse_capability(line_number: usize, value: &str) -> Result<Capability, String> {
    match value {
        "none" => Ok(Capability::None),
        "gpu-adapter" => Ok(Capability::GpuAdapter),
        "audio-output-device" => Ok(Capability::AudioOutputDevice),
        "metal-toolchain" => Ok(Capability::MetalToolchain),
        "dotnet-toolchain" => Ok(Capability::DotnetToolchain),
        _ => Err(format!(
            "breadth policy line {line_number} has unknown capability `{value}`"
        )),
    }
}

pub(super) fn valid_package(value: &str) -> bool {
    (value == "acacia"
        || value
            .strip_prefix("acacia-")
            .is_some_and(|suffix| !suffix.is_empty()))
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
