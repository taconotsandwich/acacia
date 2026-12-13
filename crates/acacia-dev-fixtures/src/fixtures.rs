use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    process::Command,
};

use acacia_engine_packages::{
    CargoFeatureContext, EDITOR_CORE_PACKAGE, REQUIRED_ENGINE_PACKAGE, ResolvedEnginePackages, catalog, package_spec,
    resolve_editor_engine_packages, scoped_cargo_features,
};

use crate::import_artifacts::{IMPORT_FIXTURE_WORKER, IMPORT_FIXTURE_WORKER_BUILD_ARGS};
use crate::target_device_artifacts::ACCEPTANCE_TARGET_DEVICE_RUNNER;
use crate::test_artifacts::{CargoArtifactSelector, capture_cargo_artifacts, contained, publish_executable};
use acacia_dev_support::workspace_artifacts::{ArtifactKind, require_produced};

/// The one build folder of every fixture executable. The rows build other
/// packages and features into it, but each names its own executable, so no
/// row's build replaces another row's.
pub const FIXTURE_TARGET: &str = "target/acacia-dev/fixtures";
// Fixture executables are captured under the acceptance size cap, which measures
// a shipped-shaped binary, without debug info or static symbol tables.
pub const FIXTURE_DEBUGINFO_ENV: &str = "CARGO_PROFILE_DEV_DEBUG";
pub const ACACIA_ENGINE_PROFILE: &str = "ACACIA_ENGINE_PROFILE";
const FIXTURE_COMMAND: &str = "fixture";

#[cfg(windows)]
pub const ACCEPTANCE_ACACIA_CLI: &str = "target/acacia-dev/acceptance-cli/debug/acacia.exe";
#[cfg(not(windows))]
pub const ACCEPTANCE_ACACIA_CLI: &str = "target/acacia-dev/acceptance-cli/debug/acacia";

#[cfg(windows)]
pub const ACCEPTANCE_EDITOR_UI_DRIVER: &str =
    "target/acacia-dev/acceptance-editor-driver/debug/examples/hierarchy-driver.exe";
#[cfg(not(windows))]
pub const ACCEPTANCE_EDITOR_UI_DRIVER: &str =
    "target/acacia-dev/acceptance-editor-driver/debug/examples/hierarchy-driver";

#[cfg(windows)]
pub const ACCEPTANCE_TEST_WORKER: &str = "target/acacia-dev/acceptance-test-worker/acacia-acceptance-test.exe";
#[cfg(not(windows))]
pub const ACCEPTANCE_TEST_WORKER: &str = "target/acacia-dev/acceptance-test-worker/acacia-acceptance-test";

const PLAY_CHILD_FIXTURE: &str = "target/acacia-dev/play-child-fixture/debug/acacia-play-child";
const CONTROLLED_PLAY_CHILD_FIXTURE: &str =
    "target/acacia-dev/controlled-play-child-fixture/debug/examples/controlled-play-child";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ProfileScope {
    None,
    PlayChild,
    AcaciaCli,
}

/// One fixture executable: the cargo build that makes it in [`FIXTURE_TARGET`],
/// and the path its consumers read, where its step copies it.
pub struct Fixture {
    pub name: &'static str,
    args: &'static [&'static str],
    scope: ProfileScope,
    executable: CargoArtifactSelector<'static>,
    pub published: &'static str,
}

/// Built with every package under any profile: the tests that import
/// through it, in many crates, enable model and other import packages in
/// their projects whatever packages their own build scopes.
pub const IMPORT_WORKER: Fixture = Fixture {
    name: "import-worker",
    args: IMPORT_FIXTURE_WORKER_BUILD_ARGS,
    scope: ProfileScope::None,
    executable: binary("import fixture worker", &["acacia-import-worker"]),
    published: IMPORT_FIXTURE_WORKER,
};
pub const PLAY_CHILD: Fixture = Fixture {
    name: "play-child",
    args: &[
        "build",
        "-p",
        "acacia-play-child",
        "--bin",
        "acacia-play-child",
        "--features",
        "test-support",
    ],
    scope: ProfileScope::PlayChild,
    executable: binary("Play child fixture", &["acacia-play-child"]),
    published: PLAY_CHILD_FIXTURE,
};
pub const CONTROLLED_PLAY_CHILD: Fixture = Fixture {
    name: "controlled-play-child",
    args: &[
        "build",
        "-p",
        "acacia-play-child",
        "--example",
        "controlled-play-child",
        "--features",
        "test-support",
    ],
    scope: ProfileScope::None,
    executable: CargoArtifactSelector {
        label: "controlled-clock Play child fixture",
        target_names: &["controlled-play-child"],
        target_kind: "example",
        test_profile: false,
    },
    published: CONTROLLED_PLAY_CHILD_FIXTURE,
};
pub const ACACIA_CLI: Fixture = Fixture {
    name: "acacia-cli",
    args: &[
        "build",
        "-p",
        "acacia-cli",
        "--bin",
        "acacia",
        "--features",
        "full,acacia-editor-cli/import-worker-fixtures,dotnet-sdk-acceptance",
    ],
    scope: ProfileScope::AcaciaCli,
    executable: binary("acceptance Acacia CLI", &["acacia"]),
    published: ACCEPTANCE_ACACIA_CLI,
};
pub const EDITOR_UI_DRIVER: Fixture = Fixture {
    name: "editor-ui-driver",
    args: &["build", "-p", "acacia-editor-ui", "--example", "hierarchy-driver"],
    scope: ProfileScope::None,
    executable: CargoArtifactSelector {
        label: "acceptance editor UI driver",
        target_names: &["hierarchy-driver"],
        target_kind: "example",
        test_profile: false,
    },
    published: ACCEPTANCE_EDITOR_UI_DRIVER,
};
pub const TEST_WORKER: Fixture = Fixture {
    name: "test-worker",
    args: &["test", "-p", "acacia-acceptance", "--lib", "--no-run"],
    scope: ProfileScope::None,
    executable: CargoArtifactSelector {
        label: "acceptance-test worker",
        target_names: &["acacia_acceptance"],
        target_kind: "lib",
        test_profile: true,
    },
    published: ACCEPTANCE_TEST_WORKER,
};
pub const TARGET_DEVICE_RUNNER: Fixture = Fixture {
    name: "target-device-runner",
    args: &[
        "build",
        "-p",
        "acacia-target-device-runner",
        "--bin",
        "acacia-target-device-runner",
    ],
    scope: ProfileScope::None,
    executable: binary("target-device runner", &["acacia-target-device-runner"]),
    published: ACCEPTANCE_TARGET_DEVICE_RUNNER,
};

const VIDEO_FIXTURE_GENERATOR: Fixture = Fixture {
    name: "video-fixture-generator",
    args: &["build", "-p", "acacia-video-fixtures", "--bin", "acacia-video-fixtures"],
    scope: ProfileScope::None,
    executable: binary("video fixture generator", &["acacia-video-fixtures"]),
    published: "target/acacia-dev/video-fixture-generator/debug/acacia-video-fixtures",
};

pub const FIXTURES: [&Fixture; 8] = [
    &IMPORT_WORKER,
    &PLAY_CHILD,
    &CONTROLLED_PLAY_CHILD,
    &ACACIA_CLI,
    &EDITOR_UI_DRIVER,
    &TEST_WORKER,
    &TARGET_DEVICE_RUNNER,
    &VIDEO_FIXTURE_GENERATOR,
];

const fn binary(label: &'static str, target_names: &'static [&'static str]) -> CargoArtifactSelector<'static> {
    CargoArtifactSelector {
        label,
        target_names,
        target_kind: "bin",
        test_profile: false,
    }
}

impl Fixture {
    pub fn named(name: &str) -> Option<&'static Self> {
        FIXTURES.into_iter().find(|fixture| fixture.name == name)
    }

    /// The build its step runs at the full engine profile.
    pub fn build_args(&self) -> Vec<&'static str> {
        let mut args = self.args.to_vec();
        args.extend(["--locked", "--target-dir", FIXTURE_TARGET]);
        args
    }

    /// The build arguments under `profile`, scoping host fixtures with
    /// `scoped_cargo_features` when `profile` is narrower than `full`.
    pub fn build_args_for_profile(&self, profile: Option<&ResolvedEnginePackages>) -> Vec<String> {
        let Some(packages) = profile.filter(|packages| !is_full_profile(packages)) else {
            return self.build_args().into_iter().map(str::to_owned).collect();
        };
        let (package, bin, features) = match self.scope {
            ProfileScope::None => return self.build_args().into_iter().map(str::to_owned).collect(),
            ProfileScope::PlayChild => {
                let mut features = scoped_cargo_features(CargoFeatureContext::PlayChild, packages);
                push_unique(&mut features, "test-support");
                ("acacia-play-child", "acacia-play-child", features)
            }
            ProfileScope::AcaciaCli => {
                let mut features = scoped_cargo_features(CargoFeatureContext::Cli, packages);
                push_unique(&mut features, "import");
                if packages.contains(EDITOR_CORE_PACKAGE) {
                    push_unique(&mut features, "editor");
                    push_unique(&mut features, "acacia-editor-cli/import-worker-fixtures");
                }
                push_unique(&mut features, "dotnet-sdk-acceptance");
                ("acacia-cli", "acacia", features)
            }
        };
        let mut args = vec![
            "build".to_owned(),
            "-p".to_owned(),
            package.to_owned(),
            "--bin".to_owned(),
            bin.to_owned(),
            "--no-default-features".to_owned(),
        ];
        if !features.is_empty() {
            args.push("--features".to_owned());
            args.push(features.join(","));
        }
        args.extend([
            "--locked".to_owned(),
            "--target-dir".to_owned(),
            FIXTURE_TARGET.to_owned(),
        ]);
        args
    }

    pub const fn build_env(&self) -> [(&'static str, &'static str); 2] {
        let (debug, strip) = if self.executable.test_profile {
            ("CARGO_PROFILE_TEST_DEBUG", "CARGO_PROFILE_TEST_STRIP")
        } else {
            (FIXTURE_DEBUGINFO_ENV, "CARGO_PROFILE_DEV_STRIP")
        };
        [(debug, "0"), (strip, "symbols")]
    }

    /// Builds the row in [`FIXTURE_TARGET`] and returns its canonical executable.
    pub fn build(&self, root: &Path) -> Result<PathBuf, String> {
        let profile = active_engine_profile()?;
        let label = self.executable.label;
        let mut command = Command::new("cargo");
        command
            .current_dir(root)
            .envs(self.build_env())
            .args(self.build_args_for_profile(profile.as_ref()))
            .arg("--message-format=json-render-diagnostics");
        let artifacts = capture_cargo_artifacts(label, &self.executable, &mut command)?;
        let [artifact] = <[PathBuf; 1]>::try_from(artifacts.into_iter().collect::<Vec<_>>())
            .map_err(|artifacts| format!("{label} build reported {} executables", artifacts.len()))?;
        contained(&artifact, &root.join(FIXTURE_TARGET), label)
    }
}

pub(crate) fn is_full_profile(packages: &ResolvedEnginePackages) -> bool {
    catalog().iter().all(|spec| packages.contains(spec.id))
}

pub(crate) fn parse_engine_profile(raw: &str) -> Result<ResolvedEnginePackages, String> {
    let mut seen = BTreeSet::new();
    let mut optional = Vec::new();
    for part in raw.split(',') {
        let id = part.trim();
        if id.is_empty() {
            return Err(format!("{ACACIA_ENGINE_PROFILE} contains an empty package id"));
        }
        if package_spec(id).is_none() {
            return Err(format!("{ACACIA_ENGINE_PROFILE}: unknown engine package `{id}`"));
        }
        if !seen.insert(id) {
            return Err(format!("{ACACIA_ENGINE_PROFILE}: duplicate engine package `{id}`"));
        }
        if id != REQUIRED_ENGINE_PACKAGE {
            optional.push(id);
        }
    }
    if seen.is_empty() {
        return Err(format!("{ACACIA_ENGINE_PROFILE} must list at least one package"));
    }
    resolve_editor_engine_packages(optional).map_err(|error| format!("{ACACIA_ENGINE_PROFILE}: {error}"))
}

pub(crate) fn active_engine_profile() -> Result<Option<ResolvedEnginePackages>, String> {
    match std::env::var(ACACIA_ENGINE_PROFILE) {
        Ok(value) if value.trim().is_empty() => Ok(None),
        Ok(value) => parse_engine_profile(&value).map(Some),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(error) => Err(format!("read {ACACIA_ENGINE_PROFILE}: {error}")),
    }
}

fn push_unique(features: &mut Vec<String>, feature: &str) {
    if !features.iter().any(|existing| existing == feature) {
        features.push(feature.to_owned());
    }
}

/// Builds one fixture row in the shared folder and copies its executable to
/// the path its consumers read.
pub fn stage_fixture(args: Vec<String>) -> Result<(), String> {
    let fixture = match args.as_slice() {
        [name] => Fixture::named(name),
        _ => None,
    }
    .ok_or_else(|| {
        let names = FIXTURES.map(|fixture| fixture.name).join("|");
        format!("{FIXTURE_COMMAND} requires one of <{names}>; received {args:?}")
    })?;
    let root = acacia_dev_support::workspace_root()?;
    let executable = fixture.build(&root)?;
    publish_executable(fixture.executable.label, &executable, &root.join(fixture.published))?;
    require_produced(&root, fixture.published, ArtifactKind::Executable)
}

#[cfg(test)]
#[path = "tests/fixtures/mod.rs"]
mod tests;
