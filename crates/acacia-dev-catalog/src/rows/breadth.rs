use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use acacia_dev_fixtures::{fixtures::PLAY_CHILD, import_artifacts::IMPORT_FIXTURE_WORKER};
use acacia_dev_support::cargo_target::CargoTestTarget;

use crate::{
    cargo_inventory::{CargoInventory, InventoryKind, InventoryPackage},
    cargo_selection::{command_selection, enabled_features},
};

use super::{Host, Libtest, Row, RowKind, Suite};

mod labels;
mod ownership;
mod partition;
pub use partition::{EXCLUDED_PACKAGES, NAMED_STEP_PACKAGES, breadth_packages, coverage_partition};
mod policy;
pub use policy::Capability;
pub(super) use policy::ROWS_WITHOUT_TESTS;
use policy::{Catalog, DefaultPolicy, Fixture, StepPolicy, Target};

pub const BUILD_IMPORT_WORKER_FIXTURE: &str = "import.build-libtest-worker";
const IMPORT_WORKER_FIXTURE: &str = "import.fixture-worker";
const MANAGED_EDITOR_OUTPUT: &str = "target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug";
const MANAGED_SOURCE_GENERATOR: &str = "target/acacia-dev/editor-declarations/bin/Acacia.SourceGenerator/debug/Acacia.SourceGenerator.dll";

const IMPORT_WORKER_OWNERS: &[&str] = &[
    "acacia-editor-cli",
    "acacia-editor-host",
    "acacia-editor-app",
    "acacia-import",
    "acacia-input-editor",
    "acacia-rendering3d-editor",
    "acacia-tweening-editor",
];
const SIBLING_IMPORT_WORKER_OWNERS: &[&str] = &["acacia-build"];

impl Capability {
    /// The `probe::<kind>` recipe the step runner checks before such a row.
    pub(super) const fn probe(self) -> Option<&'static str> {
        match self {
            Self::GpuAdapter => Some("gpu-adapter-hardware"),
            Self::AudioOutputDevice => Some("audio-output-device"),
            // The Mac's preflight passes a Metal toolchain, and only the Mac
            // runs such a row.
            Self::None | Self::DotnetToolchain | Self::MetalToolchain => None,
        }
    }

    /// The resources such a row holds while it runs: GPU rows share the
    /// adapter, audio rows the device, and .NET rows the managed build output.
    pub(super) const fn resources(self) -> &'static [&'static str] {
        match self {
            Self::GpuAdapter => &["gpu"],
            Self::DotnetToolchain => &["dotnet-output"],
            Self::AudioOutputDevice => &["audio-device"],
            Self::None | Self::MetalToolchain => &[],
        }
    }
}

impl Fixture {
    /// The fixture steps a row waits for, in the step runner's order.
    const fn waits(self) -> &'static [&'static str] {
        match self {
            Self::None => &[],
            Self::ImportWorker => &[IMPORT_WORKER_FIXTURE],
            Self::ImportWorkerAndPlayChild => &[IMPORT_WORKER_FIXTURE, "editor.play-child-fixture"],
            Self::ImportWorkerAndManagedEditor => {
                &[IMPORT_WORKER_FIXTURE, "editor.managed-declarations"]
            }
            Self::ImportWorkerPlayChildAndManagedEditor => &[
                IMPORT_WORKER_FIXTURE,
                "editor.play-child-fixture",
                "editor.managed-declarations",
            ],
            Self::PlayChildOnly => &["editor.play-child-fixture"],
            Self::SiblingImportWorker => &[IMPORT_WORKER_FIXTURE, BUILD_IMPORT_WORKER_FIXTURE],
            // Its tests find these where the fixture steps publish them in
            // the checkout, so the row sets no paths of its own.
            Self::AcceptanceExecutables => &[
                IMPORT_WORKER_FIXTURE,
                "editor.play-child-fixture",
                "acceptance.fixture-acacia-cli",
                "acceptance.fixture-editor-ui-driver",
                "acceptance.fixture-test-worker",
            ],
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct TargetRow {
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
    fn row(&self, target: Target) -> TargetRow {
        TargetRow {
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

pub fn breadth_rows(root: &Path, inventory: &CargoInventory) -> Result<Vec<Row>, String> {
    let catalog = policy::load(root)?;
    let packages = breadth_packages(inventory)?;
    let named = crate::step_catalog::named_steps(root)?;
    let tree = crate::source_modules::workspace_tree(root)?;
    let mut rows = generate_rows(inventory, &catalog, &packages)?;
    labels::label(
        &mut rows,
        &crate::platform_cfgs::platform_cfgs(root, &tree)?,
        &named,
    )?;
    ownership::partition(root, inventory, &tree, &named, rows)
}

fn generate_rows(
    inventory: &CargoInventory,
    catalog: &Catalog,
    breadth_packages: &BTreeSet<String>,
) -> Result<Vec<Row>, String> {
    validate_policy(inventory, catalog, breadth_packages)?;
    let mut rows = Vec::new();
    for entry in &catalog.explicit {
        push_declared_rows(&mut rows, entry, false)?;
    }
    for entry in &catalog.variants {
        push_wide_rows(inventory, &mut rows, entry)?;
    }
    push_default_rows(inventory, catalog, breadth_packages, &mut rows)?;
    rows.sort_by(compare_rows);
    validate_step_groups(&rows)?;
    build_rows(&rows)
}

fn validate_policy(
    inventory: &CargoInventory,
    catalog: &Catalog,
    breadth_packages: &BTreeSet<String>,
) -> Result<(), String> {
    let mut step_ids = BTreeSet::new();
    for entry in catalog.explicit.iter().chain(&catalog.variants) {
        let package = inventory.packages.get(entry.package).ok_or_else(|| {
            format!(
                "breadth policy step `{}` names package `{}` absent from Cargo metadata",
                entry.step_id, entry.package
            )
        })?;
        validate_step_prefix(entry, breadth_packages)?;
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
        if !breadth_packages.contains(entry.package) {
            return Err(format!(
                "breadth default policy package `{}` is a named-step or excluded package, not a breadth package",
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
    breadth_packages: &BTreeSet<String>,
) -> Result<(), String> {
    if !breadth_packages.contains(entry.package) {
        return Err(format!(
            "breadth policy step `{}` names `{}`, which is a named-step or excluded package, not a breadth package",
            entry.step_id, entry.package
        ));
    }
    let prefix = format!("breadth.{}", entry.package);
    if entry.step_id != prefix && !entry.step_id.starts_with(&format!("{prefix}.")) {
        return Err(format!(
            "breadth policy step `{}` does not match package `{}`",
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
        Fixture::ImportWorkerAndPlayChild => {
            matches!(
                package,
                "acacia-editor-cli" | "acacia-editor-host" | "acacia-rendering-editor"
            )
        }
        Fixture::ImportWorkerAndManagedEditor => {
            matches!(
                package,
                "acacia-animation3d-editor"
                    | "acacia-audio-workspace-editor"
                    | "acacia-editor-ui"
                    | "acacia-graph-editor"
                    | "acacia-tilemap-editor"
                    | "acacia-timeline-editor"
                    | "acacia-ui-editor"
            )
        }
        Fixture::ImportWorkerPlayChildAndManagedEditor => package == "acacia-cli",
        Fixture::PlayChildOnly => package == "acacia-play-child",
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
    rows: &mut Vec<TargetRow>,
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
    rows: &mut Vec<TargetRow>,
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
    breadth_packages: &BTreeSet<String>,
    rows: &mut Vec<TargetRow>,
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
    let replacement_packages = catalog
        .explicit
        .iter()
        .filter(|entry| entry.step_id.strip_prefix("breadth.") == Some(entry.package))
        .map(|entry| entry.package)
        .collect::<BTreeSet<_>>();
    for package_name in breadth_packages {
        let package = inventory
            .packages
            .get(package_name.as_str())
            .ok_or_else(|| {
                format!("breadth package `{package_name}` is absent from Cargo metadata")
            })?;
        let has_library = package
            .targets
            .iter()
            .any(|target| target.kind == InventoryKind::Library);
        if variant_packages.contains(package_name.as_str())
            || replacement_packages.contains(package_name.as_str())
            || (!has_library && explicit_packages.contains(package_name.as_str()))
        {
            continue;
        }
        let package_policy = defaults.get(package_name.as_str()).copied();
        push_default_package(rows, package_name, package, package_policy)?;
    }
    Ok(())
}

fn push_default_package(
    rows: &mut Vec<TargetRow>,
    package_name: &str,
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
    let step_id = leak(format!("breadth.{package_name}"));
    let name = leak(format!("{package_name} breadth tests"));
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
                if !super::INTEGRATION_TARGET_BIN_LANE_PACKAGES.contains(&package_name) {
                    let name = leak(target.name.clone());
                    targets.push(Target {
                        key: leak(format!("bin:{name}")),
                        target: CargoTestTarget::Bin(name),
                        lib_runner: None,
                    });
                }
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
    Ok(leak(format!("{rest} breadth tests")))
}

fn compare_rows(left: &TargetRow, right: &TargetRow) -> std::cmp::Ordering {
    left.step_id
        .cmp(right.step_id)
        .then_with(|| left.target_key.cmp(right.target_key))
}

fn validate_step_groups(rows: &[TargetRow]) -> Result<(), String> {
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

fn build_rows(rows: &[TargetRow]) -> Result<Vec<Row>, String> {
    let mut built = Vec::new();
    let mut offset = 0;
    while offset < rows.len() {
        let first = &rows[offset];
        let end = rows[offset..]
            .iter()
            .position(|row| row.step_id != first.step_id)
            .map_or(rows.len(), |relative| offset + relative);
        let suites = rows[offset..end]
            .iter()
            .map(|row| Suite {
                package: row.package,
                target: row.target,
                lib_runner: row.lib_runner,
            })
            .collect();
        built.push(breadth_row(first, suites));
        offset = end;
    }
    let ids = built.iter().map(|row| row.id).collect::<BTreeSet<_>>();
    if ids.len() != built.len() {
        return Err("breadth policy produced duplicate step IDs".to_owned());
    }
    Ok(built)
}

fn breadth_row(first: &TargetRow, suites: Vec<Suite>) -> Row {
    let mut env = Vec::new();
    if first.capability == Capability::GpuAdapter {
        env.push(("ACACIA_REQUIRE_GPU", "1"));
        env.push(("ACACIA_GPU_TEST_ADAPTER", "hardware"));
    }
    let mut row = Row {
        id: first.step_id,
        name: first.name,
        args: first.args.clone(),
        timeout: first.timeout,
        // Each host runs a row until `labels` finds where it runs.
        host: Host::PerHost,
        tiers: &["host"],
        env,
        workspace_env: Vec::new(),
        waits: first.fixture.waits(),
        kind: RowKind::Libtest(Libtest {
            package_wide: first.package_wide,
            suites,
            capability: first.capability,
        }),
    };
    match first.fixture {
        Fixture::None | Fixture::SiblingImportWorker | Fixture::AcceptanceExecutables => {}
        Fixture::PlayChildOnly => {
            with_executable(&mut row, "ACACIA_PLAY_CHILD_PATH", PLAY_CHILD.published);
        }
        Fixture::ImportWorker
        | Fixture::ImportWorkerAndPlayChild
        | Fixture::ImportWorkerAndManagedEditor
        | Fixture::ImportWorkerPlayChildAndManagedEditor => {
            with_executable(
                &mut row,
                "ACACIA_IMPORT_FIXTURE_WORKER_PATH",
                IMPORT_FIXTURE_WORKER,
            );
            if matches!(
                first.fixture,
                Fixture::ImportWorkerAndPlayChild | Fixture::ImportWorkerPlayChildAndManagedEditor
            ) {
                with_executable(&mut row, "ACACIA_PLAY_CHILD_PATH", PLAY_CHILD.published);
            }
            if matches!(
                first.fixture,
                Fixture::ImportWorkerAndManagedEditor
                    | Fixture::ImportWorkerPlayChildAndManagedEditor
            ) {
                row.workspace_env
                    .push(("ACACIA_EDITOR_DOTNET_DIR", MANAGED_EDITOR_OUTPUT));
                row.workspace_env.push((
                    "ACACIA_EDITOR_SOURCE_GENERATOR_PATH",
                    MANAGED_SOURCE_GENERATOR,
                ));
            }
        }
    }
    row
}

fn with_executable(row: &mut Row, variable: &'static str, path: &'static str) {
    row.workspace_env.push((variable, path));
}

fn leak(value: String) -> &'static str {
    Box::leak(value.into_boxed_str())
}

#[cfg(test)]
#[path = "../tests/rows/breadth/mod.rs"]
mod tests;
