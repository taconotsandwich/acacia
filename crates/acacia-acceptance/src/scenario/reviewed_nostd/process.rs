use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use super::{ReviewedNostdAssertion, ReviewedNostdScenario};
use crate::{
    ObservationUnit, ObservationValue, ScenarioCapability,
    scenario::{
        ScenarioScope,
        reviewed_cli::{
            CliOutput, inventory::capture_tree, run_cli_with_timeout, run_observed_process,
        },
    },
};

const PROCESS_TIMEOUT: Duration = Duration::from_secs(1_800);
const PROJECT_NAME: &str = "acacia-runtime";
const DESKTOP_TREE: &str = "exactly acacia-runtime and data/content.image";
const BARE_TREE: &str =
    "exactly acacia-runtime-linkcheck, acacia_host.h, data/content.image, and libacacia_host.a";
const BARE_EXPORTS: &str = "the reviewed acacia_host_init, acacia_host_tick, acacia_host_shutdown, and acacia_host_exit_code symbols";
const REQUIRED_EXPORTS: [&str; 4] = [
    "acacia_host_init",
    "acacia_host_tick",
    "acacia_host_shutdown",
    "acacia_host_exit_code",
];

#[derive(Debug)]
pub(super) enum NostdObservation {
    Desktop {
        tree: String,
        exit_code: u64,
        std_runtime_count: u64,
    },
    Bare {
        tree: String,
        exports: String,
    },
}

impl NostdObservation {
    pub(super) fn project(
        &self,
        scenario: ReviewedNostdScenario,
        assertion: ReviewedNostdAssertion,
    ) -> Result<Vec<(&'static str, ObservationUnit, ObservationValue)>, String> {
        match (self, scenario, assertion) {
            (
                Self::Desktop { tree, .. },
                ReviewedNostdScenario::Desktop,
                ReviewedNostdAssertion::DesktopTree,
            ) => Ok(vec![text("linked-tree.projection", tree)]),
            (
                Self::Desktop { exit_code, .. },
                ReviewedNostdScenario::Desktop,
                ReviewedNostdAssertion::DesktopExit,
            ) => Ok(vec![count("executable.exit-code", *exit_code)]),
            (
                Self::Desktop {
                    std_runtime_count, ..
                },
                ReviewedNostdScenario::Desktop,
                ReviewedNostdAssertion::DesktopGraph,
            ) => Ok(vec![count(
                "host-graph.std-runtime-count",
                *std_runtime_count,
            )]),
            (
                Self::Bare { tree, .. },
                ReviewedNostdScenario::Bare,
                ReviewedNostdAssertion::BareTree,
            ) => Ok(vec![text("linked-tree.projection", tree)]),
            (
                Self::Bare { exports, .. },
                ReviewedNostdScenario::Bare,
                ReviewedNostdAssertion::BareExports,
            ) => Ok(vec![text("staticlib.exports", exports)]),
            (observation, scenario, assertion) => Err(format!(
                "reviewed no-std assertion {assertion:?} does not match {scenario:?} observation {observation:?}"
            )),
        }
    }
}

pub(super) fn scaffold(
    scope: &mut ScenarioScope,
    scenario: ReviewedNostdScenario,
) -> Result<(), String> {
    let (workspace_root, _) = scope
        .workspace_paths()
        .ok_or_else(|| "no-std scaffold requires an installed workspace".to_owned())?;
    let project = workspace_root.join(PROJECT_NAME);
    let mut command = scope.cli_process()?.command()?;
    command
        .arg("new")
        .arg(&project)
        .args(["--template", "sample-nostd-minimal", "--no-git"]);
    let output = run_cli_with_timeout(
        scope,
        "nostd-scaffold-cli",
        "no-std template scaffold",
        command,
        PROCESS_TIMEOUT,
    )?;
    require_success(&output, "no-std template scaffold")?;
    if scenario == ReviewedNostdScenario::Bare {
        enable_bare_packages(&project.join("acacia.toml"))?;
    }
    Ok(())
}

pub(super) fn execute(
    scope: &mut ScenarioScope,
    scenario: ReviewedNostdScenario,
) -> Result<NostdObservation, String> {
    let project = project_root(scope)?;
    let mut command = scope.cli_process()?.command()?;
    command
        .arg("build")
        .arg("--project")
        .arg(&project)
        .args(["--profile", "release"]);
    if scenario == ReviewedNostdScenario::Bare {
        command.args(["--target", "bare"]);
    }
    let output = run_cli_with_timeout(
        scope,
        "nostd-build-cli",
        "no-std release build",
        command,
        PROCESS_TIMEOUT,
    )?;
    require_success(&output, "no-std release build")?;
    match scenario {
        ReviewedNostdScenario::Desktop => inspect_desktop(scope, &project),
        ReviewedNostdScenario::Bare => inspect_bare(scope, &project),
    }
}

fn inspect_desktop(scope: &mut ScenarioScope, project: &Path) -> Result<NostdObservation, String> {
    if !cfg!(any(target_os = "macos", target_os = "linux")) {
        return Err("desktop no-std acceptance requires a macOS or Linux host".to_owned());
    }
    let linked = desktop_linked_dir(project)?;
    let build_root = linked
        .parent()
        .ok_or_else(|| "desktop linked tree has no build root".to_owned())?;
    let tree = tree_projection(
        &linked,
        &["acacia-runtime", "data/content.image"],
        DESKTOP_TREE,
    )?;

    let mut command = Command::new(linked.join("acacia-runtime"));
    command.current_dir(&linked).args(["--ticks", "60"]);
    let output = run_observed_process(
        scope,
        "nostd-desktop-runtime",
        "desktop no-std runtime",
        command,
        PROCESS_TIMEOUT,
    )?;
    let exit_code = output.exit_code.map_or(u64::MAX, |code| code as u64);

    let host_manifest = build_root.join("runtime-host/Cargo.toml");
    let mut metadata = scope.cli_process()?.cargo_command()?;
    metadata
        .arg("metadata")
        .args(["--locked", "--offline", "--format-version", "1"])
        .arg("--manifest-path")
        .arg(&host_manifest);
    let output = run_observed_process(
        scope,
        "nostd-host-metadata",
        "generated no-std host metadata",
        metadata,
        PROCESS_TIMEOUT,
    )?;
    require_success(&output, "generated no-std host metadata")?;
    let metadata: serde_json::Value = serde_json::from_str(&output.stdout.text)
        .map_err(|error| format!("parse generated no-std host metadata: {error}"))?;
    let packages = metadata["packages"]
        .as_array()
        .ok_or_else(|| "generated no-std host metadata has no packages array".to_owned())?;
    let std_runtime_count = packages
        .iter()
        .filter(|package| package["name"].as_str() == Some("acacia-runtime"))
        .count() as u64;
    Ok(NostdObservation::Desktop {
        tree,
        exit_code,
        std_runtime_count,
    })
}

fn desktop_linked_dir(project: &Path) -> Result<PathBuf, String> {
    let build = project.join("builds");
    let entries = fs::read_dir(&build)
        .map_err(|error| format!("inspect desktop build root {}: {error}", build.display()))?;
    let mut matches = Vec::new();
    for entry in entries {
        let entry = entry
            .map_err(|error| format!("inspect desktop build root {}: {error}", build.display()))?;
        let linked = entry.path().join("release/linked");
        if linked.join(PROJECT_NAME).is_file() {
            matches.push(linked);
        }
    }
    match matches.as_slice() {
        [linked] => Ok(linked.clone()),
        _ => Err(format!(
            "expected exactly one desktop linked tree under {}; found {}",
            build.display(),
            matches.len()
        )),
    }
}

fn inspect_bare(scope: &mut ScenarioScope, project: &Path) -> Result<NostdObservation, String> {
    let linked = project.join("builds/bare/handheld/linked");
    let tree = tree_projection(
        &linked,
        &[
            "acacia-runtime-linkcheck",
            "acacia_host.h",
            "data/content.image",
            "libacacia_host.a",
        ],
        BARE_TREE,
    )?;
    let llvm_nm = scope
        .plan()
        .capability_decision()
        .available_leases()
        .find(|lease| lease.capability() == ScenarioCapability::BareToolchain)
        .ok_or_else(|| "bare scenario has no retained bare-toolchain lease".to_owned())?
        .bare_toolchain()?
        .llvm_nm_path()
        .to_path_buf();
    let mut command = Command::new(llvm_nm);
    command
        .args(["--defined-only", "--extern-only"])
        .arg(linked.join("libacacia_host.a"));
    let output = run_observed_process(
        scope,
        "nostd-bare-llvm-nm",
        "bare staticlib llvm-nm",
        command,
        PROCESS_TIMEOUT,
    )?;
    require_success(&output, "bare staticlib llvm-nm")?;
    let symbols = output
        .stdout
        .text
        .lines()
        .filter_map(|line| line.split_ascii_whitespace().last())
        .collect::<std::collections::BTreeSet<_>>();
    let missing = REQUIRED_EXPORTS
        .iter()
        .copied()
        .filter(|symbol| !symbols.contains(symbol))
        .collect::<Vec<_>>();
    let exports = if missing.is_empty() {
        BARE_EXPORTS.to_owned()
    } else {
        format!("missing exported symbols {missing:?}; observed {symbols:?}")
    };
    Ok(NostdObservation::Bare { tree, exports })
}

fn project_root(scope: &ScenarioScope) -> Result<PathBuf, String> {
    let (workspace_root, _) = scope
        .workspace_paths()
        .ok_or_else(|| "no-std build requires an installed workspace".to_owned())?;
    Ok(workspace_root.join(PROJECT_NAME))
}

fn enable_bare_packages(path: &Path) -> Result<(), String> {
    let manifest = fs::read_to_string(path)
        .map_err(|error| format!("read scaffolded manifest {}: {error}", path.display()))?;
    let mut manifest = toml::from_str::<toml::Value>(&manifest)
        .map_err(|error| format!("parse scaffolded manifest {}: {error}", path.display()))?;
    let enabled = manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .ok_or_else(|| "scaffolded manifest has no [engine.packages].enabled array".to_owned())?;
    for package in ["acacia-platform-build", "acacia-platform-bare"] {
        if !enabled.iter().any(|value| value.as_str() == Some(package)) {
            enabled.push(toml::Value::String(package.to_owned()));
        }
    }
    let manifest = toml::to_string(&manifest)
        .map_err(|error| format!("serialize scaffolded manifest: {error}"))?;
    fs::write(path, manifest)
        .map_err(|error| format!("write scaffolded manifest {}: {error}", path.display()))
}

fn tree_projection(root: &Path, expected: &[&str], reviewed: &str) -> Result<String, String> {
    let mut observed = capture_tree(root, root)?
        .into_iter()
        .map(|file| file.path)
        .collect::<Vec<_>>();
    observed.sort();
    if observed == expected {
        Ok(reviewed.to_owned())
    } else {
        Ok(format!("observed linked tree {observed:?}"))
    }
}

fn require_success(output: &CliOutput, description: &str) -> Result<(), String> {
    if output.exit_code == Some(0) && output.stdout.valid_utf8 && output.stderr.valid_utf8 {
        Ok(())
    } else {
        Err(format!(
            "{description} failed: exit={:?}; stdout={:?}; stderr={:?}",
            output.exit_code, output.stdout.text, output.stderr.text
        ))
    }
}

fn text(id: &'static str, value: &str) -> (&'static str, ObservationUnit, ObservationValue) {
    (
        id,
        ObservationUnit::Unitless,
        ObservationValue::Text(value.to_owned()),
    )
}

fn count(id: &'static str, value: u64) -> (&'static str, ObservationUnit, ObservationValue) {
    (id, ObservationUnit::Count, ObservationValue::U64(value))
}
