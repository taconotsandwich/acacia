use std::{
    collections::{BTreeMap, BTreeSet},
    sync::OnceLock,
    time::Duration,
};

use crate::verify::{
    breadth_batch_assignments, command_selection, enabled_features, CargoInventory,
    CargoTestTarget, EvidencePolicy, HostPlatform, InventoryKind, InventoryPackage,
    LibtestSelection, LibtestSuite, RequiredCapabilityKind, Step, StepResource,
};

#[path = "registry/policy.rs"]
mod policy;
use policy::{Capability, Catalog, DefaultPolicy, Fixture, StepPolicy, Target};

const IMPORT_WORKER_OWNERS: &[&str] = &[
    "acacia-build",
    "acacia-editor-cli",
    "acacia-editor-host",
    "acacia-editor-shell",
    "acacia-import",
];
const SIBLING_IMPORT_WORKER_OWNERS: &[&str] = &["acacia-build"];

static GENERATED_STEPS: OnceLock<Result<Vec<Step>, String>> = OnceLock::new();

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
    package_wide: bool,
    args: Vec<&'static str>,
    target_key: &'static str,
    target: CargoTestTarget,
    lib_runner: Option<&'static str>,
    timeout: u64,
    fixture: Fixture,
    capability: Capability,
}

struct RowGroup {
    step_id: &'static str,
    name: &'static str,
    package: &'static str,
    package_wide: bool,
    args: Vec<&'static str>,
    timeout: u64,
    fixture: Fixture,
    capability: Capability,
}

impl RowGroup {
    fn row(&self, target: Target) -> Row {
        Row {
            step_id: self.step_id,
            name: self.name,
            package: self.package,
            package_wide: self.package_wide,
            args: self.args.clone(),
            target_key: target.key,
            target: target.target,
            lib_runner: target.lib_runner,
            timeout: self.timeout,
            fixture: self.fixture,
            capability: self.capability,
        }
    }
}

pub(super) fn validate() -> Result<(), String> {
    cached_steps().as_ref().map(|_| ()).map_err(Clone::clone)
}

pub(super) fn steps() -> Result<Vec<Step>, String> {
    cached_steps().clone()
}

fn cached_steps() -> &'static Result<Vec<Step>, String> {
    GENERATED_STEPS.get_or_init(|| {
        let root = crate::workspace_root()
            .map_err(|error| format!("locate Cargo workspace for breadth generation: {error}"))?;
        let inventory = CargoInventory::workspace(&root)?;
        let catalog = policy::load(&root)?;
        let batches = breadth_batch_assignments()?;
        generate_steps(&inventory, &catalog, &batches)
    })
}

fn generate_steps(
    inventory: &CargoInventory,
    catalog: &Catalog,
    batches: &BTreeMap<String, &'static str>,
) -> Result<Vec<Step>, String> {
    validate_policy(inventory, catalog, batches)?;
    let mut rows = Vec::new();
    for entry in &catalog.explicit {
        push_declared_rows(&mut rows, entry, false)?;
    }
    for entry in &catalog.variants {
        push_wide_rows(inventory, &mut rows, entry)?;
    }
    push_default_rows(inventory, catalog, batches, &mut rows)?;
    rows.sort_by(compare_rows);
    validate_step_groups(&rows)?;
    let steps = build_steps(rows)?;
    inventory.validate_generated_breadth_steps(&steps)?;
    Ok(steps)
}

fn validate_policy(
    inventory: &CargoInventory,
    catalog: &Catalog,
    batches: &BTreeMap<String, &'static str>,
) -> Result<(), String> {
    let mut step_ids = BTreeSet::new();
    for entry in catalog.explicit.iter().chain(&catalog.variants) {
        let package = inventory.packages.get(entry.package).ok_or_else(|| {
            format!(
                "breadth policy step `{}` names package `{}` absent from Cargo metadata",
                entry.step_id, entry.package
            )
        })?;
        validate_step_prefix(entry, batches)?;
        validate_fixture(entry.package, entry.fixture)?;
        validate_command(entry.package, package, &entry.args)?;
        if !step_ids.insert(entry.step_id) {
            return Err(format!(
                "breadth policy has duplicate step ID `{}`",
                entry.step_id
            ));
        }
    }
    let mut default_packages = BTreeSet::new();
    for entry in &catalog.defaults {
        let package = inventory.packages.get(entry.package).ok_or_else(|| {
            format!(
                "breadth default policy names package `{}` absent from Cargo metadata",
                entry.package
            )
        })?;
        if !batches.contains_key(entry.package) {
            return Err(format!(
                "breadth default policy package `{}` has no coverage-batch assignment",
                entry.package
            ));
        }
        if !default_packages.insert(entry.package) {
            return Err(format!(
                "breadth policy has duplicate default row for `{}`",
                entry.package
            ));
        }
        validate_fixture(entry.package, entry.fixture)?;
        if let Some(args) = &entry.args {
            validate_command(entry.package, package, args)?;
        }
    }
    Ok(())
}

fn validate_step_prefix(
    entry: &StepPolicy,
    batches: &BTreeMap<String, &'static str>,
) -> Result<(), String> {
    let batch = batches.get(entry.package).ok_or_else(|| {
        format!(
            "breadth policy step `{}` has no coverage-batch assignment for `{}`",
            entry.step_id, entry.package
        )
    })?;
    let prefix = format!("breadth.{batch}.{}", entry.package);
    if entry.step_id != prefix && !entry.step_id.starts_with(&format!("{prefix}.")) {
        return Err(format!(
            "breadth policy step `{}` does not match package `{}` in batch `{batch}`",
            entry.step_id, entry.package
        ));
    }
    Ok(())
}

fn validate_command(
    package_name: &str,
    package: &InventoryPackage,
    args: &[&str],
) -> Result<(), String> {
    let selection = command_selection(args)
        .map_err(|error| format!("breadth policy for `{package_name}`: {error}"))?;
    enabled_features(package_name, package, &selection.cargo)
        .map_err(|error| format!("breadth policy for `{package_name}`: {error}"))?;
    Ok(())
}

fn validate_fixture(package: &str, fixture: Fixture) -> Result<(), String> {
    let valid = match fixture {
        Fixture::None => true,
        Fixture::ImportWorker => IMPORT_WORKER_OWNERS.contains(&package),
        Fixture::SiblingImportWorker => SIBLING_IMPORT_WORKER_OWNERS.contains(&package),
        Fixture::AcceptanceExecutables => package == "acacia-acceptance",
    };
    if valid {
        Ok(())
    } else {
        Err(format!(
            "breadth policy assigns an invalid fixture to `{package}`"
        ))
    }
}

fn push_declared_rows(
    rows: &mut Vec<Row>,
    entry: &StepPolicy,
    package_wide: bool,
) -> Result<(), String> {
    let name = match entry.name {
        Some(name) => name,
        None => derived_name(entry.step_id)?,
    };
    let group = RowGroup {
        step_id: entry.step_id,
        name,
        package: entry.package,
        package_wide,
        args: entry.args.clone(),
        timeout: entry.timeout,
        fixture: entry.fixture,
        capability: entry.capability,
    };
    for target in &entry.targets {
        rows.push(group.row(target.clone()));
    }
    Ok(())
}

fn push_wide_rows(
    inventory: &CargoInventory,
    rows: &mut Vec<Row>,
    entry: &StepPolicy,
) -> Result<(), String> {
    let package = &inventory.packages[entry.package];
    let targets = wide_targets(entry.package, package, &entry.args)?;
    let group = RowGroup {
        step_id: entry.step_id,
        name: derived_name(entry.step_id)?,
        package: entry.package,
        package_wide: true,
        args: entry.args.clone(),
        timeout: entry.timeout,
        fixture: entry.fixture,
        capability: entry.capability,
    };
    for target in targets {
        rows.push(group.row(target));
    }
    Ok(())
}

fn push_default_rows(
    inventory: &CargoInventory,
    catalog: &Catalog,
    batches: &BTreeMap<String, &'static str>,
    rows: &mut Vec<Row>,
) -> Result<(), String> {
    let defaults = catalog
        .defaults
        .iter()
        .map(|entry| (entry.package, entry))
        .collect::<BTreeMap<_, _>>();
    let variant_packages = catalog
        .variants
        .iter()
        .map(|entry| entry.package)
        .collect::<BTreeSet<_>>();
    let explicit_packages = catalog
        .explicit
        .iter()
        .map(|entry| entry.package)
        .collect::<BTreeSet<_>>();
    for (package_name, batch) in batches {
        let package = inventory.packages.get(package_name.as_str()).ok_or_else(|| {
            format!(
                "coverage batch `{batch}` names package `{package_name}` absent from Cargo metadata"
            )
        })?;
        let has_library = package
            .targets
            .iter()
            .any(|target| target.kind == InventoryKind::Library);
        if variant_packages.contains(package_name.as_str())
            || (!has_library && explicit_packages.contains(package_name.as_str()))
        {
            continue;
        }
        let package_policy = defaults.get(package_name.as_str()).copied();
        push_default_package(rows, package_name, batch, package, package_policy)?;
    }
    Ok(())
}

fn push_default_package(
    rows: &mut Vec<Row>,
    package_name: &str,
    batch: &str,
    package: &InventoryPackage,
    policy: Option<&DefaultPolicy>,
) -> Result<(), String> {
    let package_name = policy.map_or_else(|| leak(package_name.to_owned()), |entry| entry.package);
    let args = policy
        .and_then(|entry| entry.args.clone())
        .unwrap_or_else(|| vec!["test", "-p", package_name]);
    let timeout = policy.map_or(600, |entry| entry.timeout);
    let fixture = policy.map_or(Fixture::None, |entry| entry.fixture);
    let capability = policy.map_or(Capability::None, |entry| entry.capability);
    let step_id = leak(format!("breadth.{batch}.{package_name}"));
    let name = leak(format!(
        "{} {package_name} breadth tests",
        batch.to_ascii_uppercase()
    ));
    let group = RowGroup {
        step_id,
        name,
        package: package_name,
        package_wide: true,
        args,
        timeout,
        fixture,
        capability,
    };
    for target in wide_targets(package_name, package, &group.args)? {
        rows.push(group.row(target));
    }
    Ok(())
}

fn wide_targets(
    package_name: &str,
    package: &InventoryPackage,
    args: &[&str],
) -> Result<Vec<Target>, String> {
    let selection = command_selection(args)
        .map_err(|error| format!("breadth policy for `{package_name}`: {error}"))?;
    if !selection.cargo.targets.is_empty() || selection.filter_before_harness {
        return Err(format!(
            "breadth wide policy for `{package_name}` must select the whole package"
        ));
    }
    let enabled = enabled_features(package_name, package, &selection.cargo)?;
    let mut targets = Vec::new();
    for target in &package.targets {
        if !target.tested_by_default || !target.feature_configuration_matches(&enabled) {
            continue;
        }
        match target.kind {
            InventoryKind::Library if target.uses_libtest_harness => {
                let name = leak(target.name.clone());
                if target.doctest {
                    targets.push(Target {
                        key: leak(format!("doc:{name}")),
                        target: CargoTestTarget::DocTests(name),
                        lib_runner: None,
                    });
                }
                let canonical = package_name.replace('-', "_");
                targets.push(Target {
                    key: "lib",
                    target: CargoTestTarget::Lib,
                    lib_runner: (target.name != canonical).then_some(name),
                });
            }
            InventoryKind::Binary if target.uses_libtest_harness => {
                let name = leak(target.name.clone());
                targets.push(Target {
                    key: leak(format!("bin:{name}")),
                    target: CargoTestTarget::Bin(name),
                    lib_runner: None,
                });
            }
            InventoryKind::IntegrationTest if target.uses_libtest_harness => {
                let name = leak(target.name.clone());
                targets.push(Target {
                    key: leak(format!("test:{name}")),
                    target: CargoTestTarget::IntegrationTest(name),
                    lib_runner: None,
                });
            }
            InventoryKind::CustomBuild => {}
            _ => {
                return Err(format!(
                    "breadth wide policy for `{package_name}` selects unsupported {} target `{}`",
                    target.target_kind, target.name
                ));
            }
        }
    }
    targets.sort_by_key(|target| target.key);
    if targets.is_empty() {
        return Err(format!(
            "breadth wide policy for `{package_name}` selects no libtest targets"
        ));
    }
    Ok(targets)
}

fn derived_name(step_id: &str) -> Result<&'static str, String> {
    let rest = step_id
        .strip_prefix("breadth.")
        .ok_or_else(|| format!("invalid breadth step ID `{step_id}`"))?;
    let (batch, label) = rest
        .split_once('.')
        .ok_or_else(|| format!("invalid breadth step ID `{step_id}`"))?;
    Ok(leak(format!(
        "{} {label} breadth tests",
        batch.to_ascii_uppercase()
    )))
}

fn compare_rows(left: &Row, right: &Row) -> std::cmp::Ordering {
    batch_rank(left.step_id)
        .cmp(&batch_rank(right.step_id))
        .then_with(|| left.step_id.cmp(right.step_id))
        .then_with(|| left.target_key.cmp(right.target_key))
}

fn batch_rank(step_id: &str) -> u8 {
    step_id
        .strip_prefix("breadth.e")
        .and_then(|rest| rest.split_once('.'))
        .and_then(|(batch, _)| batch.parse().ok())
        .unwrap_or(u8::MAX)
}

fn validate_step_groups(rows: &[Row]) -> Result<(), String> {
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
                || row.package_wide != first.package_wide
                || row.args != first.args
                || row.timeout != first.timeout
                || row.fixture != first.fixture
                || row.capability != first.capability
            {
                return Err(format!(
                    "breadth step `{}` has inconsistent command fields",
                    first.step_id
                ));
            }
        }
        if rows[offset..end]
            .windows(2)
            .any(|pair| pair[0].target_key >= pair[1].target_key)
        {
            return Err(format!(
                "breadth step `{}` has duplicate or unsorted targets",
                first.step_id
            ));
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
                LibtestSuite::new(row.package, row.target).with_lib_runner(row.lib_runner)
            })
            .collect::<Vec<_>>();
        let command = command_selection(&first.args)
            .map_err(|error| format!("breadth step `{}`: {error}", first.step_id))?;
        if command.include_ignored {
            return Err(format!(
                "breadth step `{}` cannot use unmodeled include-ignored selection",
                first.step_id
            ));
        }
        let selection = LibtestSelection::new(command.filter, command.exact, command.ignored_only)
            .with_package_wide(first.package_wide);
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
        return Err("breadth policy produced duplicate step IDs".to_owned());
    }
    Ok(steps)
}

fn leak(value: String) -> &'static str {
    Box::leak(value.into_boxed_str())
}

#[cfg(test)]
#[path = "../../tests/verify_steps/breadth/registry/mod.rs"]
mod tests;
