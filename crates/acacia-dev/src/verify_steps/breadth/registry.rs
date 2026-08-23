use std::{collections::BTreeSet, str::from_utf8, time::Duration};

use crate::verify::{
    command_selection, CargoTestTarget, EvidencePolicy, HostPlatform, LibtestSelection,
    LibtestSuite, RequiredCapabilityKind, Step, StepId, StepResource,
};

use super::super::inventories;

const HEADER: &str =
    "step_id\tname\tpackage\tselection\targs\ttarget\trequired\tignored\ttimeout\tfixture\tcapability";
const E9: &[u8] = include_bytes!("e9.tsv");
const E10: &[u8] = include_bytes!("e10.tsv");
const E11: &[u8] = include_bytes!("e11.tsv");
const E12: &[u8] = include_bytes!("e12.tsv");
const IMPORT_WORKER_OWNERS: &[&str] = &[
    "acacia-build",
    "acacia-editor-cli",
    "acacia-editor-host",
    "acacia-editor-shell",
    "acacia-import",
];
/// Packages whose tests resolve the import worker as a sibling of the running
/// libtest host instead of through `ACACIA_IMPORT_FIXTURE_WORKER_PATH`.
const SIBLING_IMPORT_WORKER_OWNERS: &[&str] = &["acacia-build"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SelectionMode {
    PackageWide,
    Explicit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Fixture {
    None,
    ImportWorker,
    SiblingImportWorker,
    AcceptanceExecutables,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Capability {
    None,
    DotnetToolchain,
    GpuAdapter,
    AudioOutputDevice,
    MetalToolchain,
}

impl Capability {
    const fn requirement(self) -> Option<RequiredCapabilityKind> {
        match self {
            Self::None | Self::DotnetToolchain => None,
            Self::GpuAdapter => Some(RequiredCapabilityKind::GpuAdapter),
            Self::AudioOutputDevice => Some(RequiredCapabilityKind::AudioOutputDevice),
            Self::MetalToolchain => Some(RequiredCapabilityKind::MetalToolchain),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Row {
    step_id: &'static str,
    name: &'static str,
    package: &'static str,
    selection: SelectionMode,
    args: Vec<&'static str>,
    target_key: &'static str,
    target: CargoTestTarget,
    lib_runner: Option<&'static str>,
    required: Vec<&'static str>,
    ignored: Vec<&'static str>,
    timeout: u64,
    fixture: Fixture,
    capability: Capability,
}

pub(super) fn validate() -> Result<(), String> {
    parse_all().map(|_| ())
}

pub(super) fn steps() -> Result<Vec<Step>, String> {
    build_steps(parse_all()?)
}

fn parse_all() -> Result<Vec<Row>, String> {
    let recorded = inventories::recorded()?;
    let mut rows = Vec::new();
    for (batch, bytes) in [("e9", E9), ("e10", E10), ("e11", E11), ("e12", E12)] {
        rows.extend(parse_shard_with(batch, bytes, recorded)?);
    }
    Ok(rows)
}

fn parse_shard_with(
    batch: &str,
    bytes: &'static [u8],
    recorded: &inventories::Shard,
) -> Result<Vec<Row>, String> {
    let source =
        from_utf8(bytes).map_err(|error| format!("breadth {batch} registry is not UTF-8: {error}"))?;
    if !source.ends_with('\n') {
        return Err(format!(
            "breadth {batch} registry must end with one newline"
        ));
    }
    let mut lines = source.lines();
    if lines.next() != Some(HEADER) {
        return Err(format!(
            "breadth {batch} registry must start with the exact schema header"
        ));
    }
    let mut rows = Vec::new();
    let mut previous: Option<(&str, &str)> = None;
    for (offset, line) in lines.enumerate() {
        let line_number = offset + 2;
        if line.is_empty() || line.trim() != line {
            return Err(format!(
                "breadth {batch} line {line_number} must be nonempty with no surrounding whitespace"
            ));
        }
        let fields = line.split('\t').collect::<Vec<_>>();
        if fields.len() != 11 {
            return Err(format!(
                "breadth {batch} line {line_number} must contain exactly 11 tab-separated fields"
            ));
        }
        let row = parse_row(batch, line_number, &fields, recorded)?;
        let key = (row.step_id, row.target_key);
        if previous.is_some_and(|previous| previous >= key) {
            return Err(format!(
                "breadth {batch} rows must be strictly sorted by step and target at line {line_number}"
            ));
        }
        previous = Some(key);
        rows.push(row);
    }
    validate_step_groups(batch, &rows)?;
    Ok(rows)
}

fn parse_row(
    batch: &str,
    line_number: usize,
    fields: &[&'static str],
    recorded: &inventories::Shard,
) -> Result<Row, String> {
    let step_id = fields[0];
    if !StepId::new(step_id).is_valid()
        || !step_id.starts_with(&format!("breadth.{batch}."))
        || step_id.ends_with('.')
    {
        return Err(format!(
            "breadth {batch} line {line_number} has invalid step ID `{step_id}`"
        ));
    }
    let name = fields[1];
    if name.is_empty() || name.contains('|') || name.contains(';') {
        return Err(format!(
            "breadth {batch} line {line_number} has invalid display name"
        ));
    }
    let package = fields[2];
    if !valid_package(package) {
        return Err(format!(
            "breadth {batch} line {line_number} has invalid package `{package}`"
        ));
    }
    let selection = match fields[3] {
        "wide" => SelectionMode::PackageWide,
        "explicit" => SelectionMode::Explicit,
        value => {
            return Err(format!(
                "breadth {batch} line {line_number} has unknown selection `{value}`"
            ))
        }
    };
    let args = parse_args(batch, line_number, package, fields[4])?;
    let (target_key, target, lib_runner) = parse_target(batch, line_number, fields[5])?;
    let required = parse_names(batch, line_number, "required", fields[6])?;
    let ignored = parse_names(batch, line_number, "ignored", fields[7])?;
    if required.iter().any(|name| ignored.contains(name)) {
        return Err(format!(
            "breadth {batch} line {line_number} lists a test as both required and ignored"
        ));
    }
    validate_against_inventory(
        batch,
        line_number,
        step_id,
        package,
        target_key,
        &required,
        recorded,
    )?;
    let timeout = fields[8].parse::<u64>().map_err(|_| {
        format!(
            "breadth {batch} line {line_number} has invalid timeout `{}`",
            fields[8]
        )
    })?;
    if !(30..=1800).contains(&timeout) {
        return Err(format!(
            "breadth {batch} line {line_number} timeout must be between 30 and 1800 seconds"
        ));
    }
    let fixture = match fields[9] {
        "none" => Fixture::None,
        "import-worker" if IMPORT_WORKER_OWNERS.contains(&package) => Fixture::ImportWorker,
        "import-worker" => {
            return Err(format!(
                "breadth {batch} line {line_number} assigns the import worker to `{package}`"
            ))
        }
        "sibling-import-worker" if SIBLING_IMPORT_WORKER_OWNERS.contains(&package) => {
            Fixture::SiblingImportWorker
        }
        "sibling-import-worker" => {
            return Err(format!(
                "breadth {batch} line {line_number} assigns the sibling import worker to `{package}`"
            ))
        }
        "acceptance-executables" if package == "acacia-acceptance" => {
            Fixture::AcceptanceExecutables
        }
        "acceptance-executables" => {
            return Err(format!(
                "breadth {batch} line {line_number} assigns acceptance executables to `{package}`"
            ))
        }
        value => {
            return Err(format!(
                "breadth {batch} line {line_number} has unknown fixture `{value}`"
            ))
        }
    };
    let capability = match fields[10] {
        "none" => Capability::None,
        "gpu-adapter" => Capability::GpuAdapter,
        "audio-output-device" => Capability::AudioOutputDevice,
        "metal-toolchain" => Capability::MetalToolchain,
        "dotnet-toolchain" => Capability::DotnetToolchain,
        value => {
            return Err(format!(
                "breadth {batch} line {line_number} has unknown capability `{value}`"
            ))
        }
    };
    Ok(Row {
        step_id,
        name,
        package,
        selection,
        args,
        target_key,
        target,
        lib_runner,
        required,
        ignored,
        timeout,
        fixture,
        capability,
    })
}

fn parse_args(
    batch: &str,
    line_number: usize,
    package: &str,
    value: &'static str,
) -> Result<Vec<&'static str>, String> {
    let args = value.split('|').collect::<Vec<_>>();
    if args.iter().any(|argument| argument.is_empty()) || args.first() != Some(&"test") {
        return Err(format!(
            "breadth {batch} line {line_number} has noncanonical Cargo arguments"
        ));
    }
    let package_pairs = args
        .windows(2)
        .filter(|pair| pair[0] == "-p" && pair[1] == package)
        .count();
    if package_pairs != 1 || args.iter().filter(|arg| **arg == "-p").count() != 1 {
        return Err(format!(
            "breadth {batch} line {line_number} must select package `{package}` exactly once"
        ));
    }
    Ok(args)
}

fn parse_target(
    batch: &str,
    line_number: usize,
    value: &'static str,
) -> Result<(&'static str, CargoTestTarget, Option<&'static str>), String> {
    if value == "lib" {
        return Ok((value, CargoTestTarget::Lib, None));
    }
    let Some((kind, name)) = value.split_once(':') else {
        return Err(format!(
            "breadth {batch} line {line_number} has invalid target `{value}`"
        ));
    };
    if !valid_target_name(name) {
        return Err(format!(
            "breadth {batch} line {line_number} has invalid target name `{name}`"
        ));
    }
    if kind == "lib" {
        return Ok(("lib", CargoTestTarget::Lib, Some(name)));
    }
    let target = match kind {
        "doc" => CargoTestTarget::DocTests(name),
        "bin" => CargoTestTarget::Bin(name),
        "test" => CargoTestTarget::IntegrationTest(name),
        _ => {
            return Err(format!(
                "breadth {batch} line {line_number} has unknown target kind `{kind}`"
            ))
        }
    };
    Ok((value, target, None))
}

/// Holds the row's sentinels against the recording they describe.
///
/// The row asserts which behaviour must be covered and the inventory measures
/// what ran, so the two can only disagree by mistake: a sentinel the suite never
/// runs is a typo or a rename, and a suite that runs tests without naming one
/// has nothing a human vouched for.
///
/// A row with nothing recorded yet is left alone. It has to be, or no row could
/// ever be recorded a first time; the gate refuses the empty inventory when the
/// step actually runs.
fn validate_against_inventory(
    batch: &str,
    line_number: usize,
    step_id: &str,
    package: &str,
    target_key: &str,
    required: &[&str],
    recorded: &inventories::Shard,
) -> Result<(), String> {
    let sections = recorded
        .iter()
        .filter(|(key, _)| {
            key.step_id == step_id && key.package == package && key.target_key == target_key
        })
        .map(|(_, names)| names);
    for names in sections {
        if names.is_empty() {
            continue;
        }
        if required.is_empty() {
            return Err(format!(
                "breadth {batch} line {line_number} needs a semantic sentinel for a nonempty suite"
            ));
        }
        if let Some(missing) = required
            .iter()
            .find(|name| !names.iter().any(|recorded| recorded == *name))
        {
            return Err(format!(
                "breadth {batch} line {line_number} requires `{missing}`, which its recorded inventory does not list"
            ));
        }
    }
    Ok(())
}

fn parse_names(
    batch: &str,
    line_number: usize,
    field: &str,
    value: &'static str,
) -> Result<Vec<&'static str>, String> {
    if value == "-" {
        return Ok(Vec::new());
    }
    let names = value.split(';').collect::<Vec<_>>();
    if names.iter().any(|name| {
        name.is_empty()
            || name.trim() != *name
            || name.bytes().any(|byte| byte.is_ascii_control())
    }) || names.windows(2).any(|pair| pair[0] >= pair[1])
    {
        return Err(format!(
            "breadth {batch} line {line_number} has noncanonical {field} names"
        ));
    }
    Ok(names)
}

fn validate_step_groups(batch: &str, rows: &[Row]) -> Result<(), String> {
    let mut offset = 0;
    while offset < rows.len() {
        let first = &rows[offset];
        let end = rows[offset..]
            .iter()
            .position(|row| row.step_id != first.step_id)
            .map_or(rows.len(), |relative| offset + relative);
        for row in &rows[offset + 1..end] {
            if row.name != first.name
                || row.package != first.package
                || row.selection != first.selection
                || row.args != first.args
                || row.timeout != first.timeout
                || row.fixture != first.fixture
                || row.capability != first.capability
            {
                return Err(format!(
                    "breadth {batch} step `{}` has inconsistent command fields",
                    first.step_id
                ));
            }
        }
        offset = end;
    }
    Ok(())
}

fn build_steps(rows: Vec<Row>) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    let mut offset = 0;
    while offset < rows.len() {
        let first = &rows[offset];
        let end = rows[offset..]
            .iter()
            .position(|row| row.step_id != first.step_id)
            .map_or(rows.len(), |relative| offset + relative);
        let suites = rows[offset..end]
            .iter()
            .map(|row| {
                LibtestSuite::new(row.package, row.target, row.required.clone())
                    .with_lib_runner(row.lib_runner)
                    .with_expected_ignored(row.ignored.clone())
            })
            .collect::<Vec<_>>();
        let suites = super::recorded_passed_inventories(first.step_id, suites);
        let command = command_selection(&first.args)
            .map_err(|error| format!("breadth step `{}`: {error}", first.step_id))?;
        if command.include_ignored {
            return Err(format!(
                "breadth step `{}` cannot use unmodeled include-ignored selection",
                first.step_id
            ));
        }
        let selection =
            LibtestSelection::new(command.filter, command.exact, command.ignored_only)
            .with_package_wide(first.selection == SelectionMode::PackageWide);
        let evidence = match first.capability.requirement() {
            Some(capability) => EvidencePolicy::required_libtest(capability, selection, suites),
            None => EvidencePolicy::libtest(selection, suites),
        };
        let mut step = Step::command(
            first.step_id,
            first.name,
            "cargo",
            first.args.clone(),
        )
        .with_evidence(evidence)
        .requiring_host(HostPlatform::MacOsAarch64)
        .with_env("CARGO_BUILD_JOBS", "4")
        .with_timeout(Duration::from_secs(first.timeout));
        if first.capability == Capability::GpuAdapter {
            step = step
                .with_env("ACACIA_REQUIRE_GPU", "1")
                .with_env("ACACIA_GPU_TEST_ADAPTER", "hardware");
        } else {
            step = step.with_env("RUST_TEST_THREADS", "1");
        }
        if first.capability == Capability::DotnetToolchain {
            step = step.using_exclusive_resource(StepResource::DotnetOutput);
        }
        step = match first.fixture {
            Fixture::None => step,
            Fixture::ImportWorker => step
                .with_workspace_env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", super::IMPORT_FIXTURE_WORKER)
                .requiring_workspace_executable(super::IMPORT_FIXTURE_WORKER),
            // The staged sibling has no declarable path, so the worker artifact
            // plus the staging step's own order edge carry the dependency.
            Fixture::SiblingImportWorker => step
                .requiring_workspace_executable(super::IMPORT_FIXTURE_WORKER)
                .after(super::BUILD_IMPORT_WORKER_FIXTURE),
            Fixture::AcceptanceExecutables => super::with_acceptance_executables(step),
        };
        steps.push(step);
        offset = end;
    }
    let ids = steps
        .iter()
        .map(|step| step.id.as_str())
        .collect::<BTreeSet<_>>();
    if ids.len() != steps.len() {
        return Err("breadth registry produced duplicate step IDs".to_owned());
    }
    Ok(steps)
}

fn valid_package(value: &str) -> bool {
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
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_".contains(&byte)
        })
}

#[cfg(test)]
#[path = "../../tests/verify_steps/breadth/registry/mod.rs"]
mod tests;
