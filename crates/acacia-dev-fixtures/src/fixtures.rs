use std::{
    collections::BTreeSet,
    fmt,
    path::{Path, PathBuf},
    process::Command,
};

use acacia_dev_support::{
    WorkspaceRootError,
    workspace_artifacts::{ArtifactKind, WorkspaceArtifactError, require_produced},
};
use acacia_engine_packages::{
    CargoFeatureContext, EDITOR_CORE_PACKAGE, EnginePackageError, REQUIRED_ENGINE_PACKAGE, ResolvedEnginePackages,
    catalog, package_spec, resolve_editor_engine_packages, scoped_cargo_features,
};

use crate::import_artifacts::{IMPORT_FIXTURE_WORKER, IMPORT_FIXTURE_WORKER_BUILD_ARGS};
use crate::test_artifacts::{
    ArtifactError, CargoArtifactSelector, capture_cargo_artifacts, contained, publish_executable,
};

#[derive(Debug)]
pub enum FixtureError {
    InvalidFixtureArg {
        received: Vec<String>,
    },
    WorkspaceRoot(WorkspaceRootError),
    Artifact(ArtifactError),
    WorkspaceArtifact(WorkspaceArtifactError),
    UnexpectedExecutableCount {
        label: &'static str,
        count: usize,
    },
    EmptyProfilePackageId,
    UnknownProfilePackage {
        id: String,
    },
    DuplicateProfilePackage {
        id: String,
    },
    EmptyProfile,
    ResolveProfile(EnginePackageError),
    ReadProfileEnv(std::env::VarError),
}

impl fmt::Display for FixtureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFixtureArg { received } => {
                let names = FIXTURES.map(|fixture| fixture.name).join("|");
                write!(f, "{FIXTURE_COMMAND} requires one of <{names}>; received {received:?}")
            }
            Self::WorkspaceRoot(error) => error.fmt(f),
            Self::Artifact(error) => error.fmt(f),
            Self::WorkspaceArtifact(error) => error.fmt(f),
            Self::UnexpectedExecutableCount { label, count } => {
                write!(f, "{label} build reported {count} executables")
            }
            Self::EmptyProfilePackageId => write!(f, "{ACACIA_ENGINE_PROFILE} contains an empty package id"),
            Self::UnknownProfilePackage { id } => {
                write!(f, "{ACACIA_ENGINE_PROFILE}: unknown engine package `{id}`")
            }
            Self::DuplicateProfilePackage { id } => {
                write!(f, "{ACACIA_ENGINE_PROFILE}: duplicate engine package `{id}`")
            }
            Self::EmptyProfile => write!(f, "{ACACIA_ENGINE_PROFILE} must list at least one package"),
            Self::ResolveProfile(error) => write!(f, "{ACACIA_ENGINE_PROFILE}: {error}"),
            Self::ReadProfileEnv(error) => write!(f, "read {ACACIA_ENGINE_PROFILE}: {error}"),
        }
    }
}

impl std::error::Error for FixtureError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::WorkspaceRoot(error) => Some(error),
            Self::Artifact(error) => Some(error),
            Self::WorkspaceArtifact(error) => Some(error),
            Self::ResolveProfile(error) => Some(error),
            Self::ReadProfileEnv(error) => Some(error),
            Self::InvalidFixtureArg { .. }
            | Self::UnexpectedExecutableCount { .. }
            | Self::EmptyProfilePackageId
            | Self::UnknownProfilePackage { .. }
            | Self::DuplicateProfilePackage { .. }
            | Self::EmptyProfile => None,
        }
    }
}

impl From<WorkspaceRootError> for FixtureError {
    fn from(error: WorkspaceRootError) -> Self {
        Self::WorkspaceRoot(error)
    }
}

impl From<ArtifactError> for FixtureError {
    fn from(error: ArtifactError) -> Self {
        Self::Artifact(error)
    }
}

impl From<WorkspaceArtifactError> for FixtureError {
    fn from(error: WorkspaceArtifactError) -> Self {
        Self::WorkspaceArtifact(error)
    }
}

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
const ACCEPTANCE_TARGET_DEVICE_RUNNER: &str =
    "target/acacia-dev/acceptance-target-device-runner/acacia-target-device-runner.exe";
#[cfg(not(windows))]
const ACCEPTANCE_TARGET_DEVICE_RUNNER: &str =
    "target/acacia-dev/acceptance-target-device-runner/acacia-target-device-runner";

const PLAY_CHILD_FIXTURE: &str = "target/acacia-dev/play-child-fixture/debug/acacia-play-child";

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
pub const ACACIA_CLI: Fixture = Fixture {
    name: "acacia-cli",
    args: &[
        "build",
        "-p",
        "acacia-cli",
        "--bin",
        "acacia",
        "--features",
        "full,acacia-editor-cli/import-worker-fixtures",
    ],
    scope: ProfileScope::AcaciaCli,
    executable: binary("acceptance Acacia CLI", &["acacia"]),
    published: ACCEPTANCE_ACACIA_CLI,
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

pub const FIXTURES: [&Fixture; 5] = [
    &IMPORT_WORKER,
    &PLAY_CHILD,
    &ACACIA_CLI,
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
    pub fn build(&self, root: &Path) -> Result<PathBuf, FixtureError> {
        let profile = active_engine_profile()?;
        let label = self.executable.label;
        let mut command = Command::new("cargo");
        command
            .current_dir(root)
            .envs(self.build_env())
            .args(self.build_args_for_profile(profile.as_ref()))
            .arg("--message-format=json-render-diagnostics");
        let artifacts = capture_cargo_artifacts(label, &self.executable, &mut command)?;
        let [artifact] = <[PathBuf; 1]>::try_from(artifacts.into_iter().collect::<Vec<_>>()).map_err(|artifacts| {
            FixtureError::UnexpectedExecutableCount {
                label,
                count: artifacts.len(),
            }
        })?;
        Ok(contained(&artifact, &root.join(FIXTURE_TARGET), label)?)
    }
}

pub(crate) fn is_full_profile(packages: &ResolvedEnginePackages) -> bool {
    catalog().iter().all(|spec| packages.contains(spec.id))
}

pub(crate) fn parse_engine_profile(raw: &str) -> Result<ResolvedEnginePackages, FixtureError> {
    let mut seen = BTreeSet::new();
    let mut optional = Vec::new();
    for part in raw.split(',') {
        let id = part.trim();
        if id.is_empty() {
            return Err(FixtureError::EmptyProfilePackageId);
        }
        if package_spec(id).is_none() {
            return Err(FixtureError::UnknownProfilePackage { id: id.to_owned() });
        }
        if !seen.insert(id) {
            return Err(FixtureError::DuplicateProfilePackage { id: id.to_owned() });
        }
        if id != REQUIRED_ENGINE_PACKAGE {
            optional.push(id);
        }
    }
    if seen.is_empty() {
        return Err(FixtureError::EmptyProfile);
    }
    resolve_editor_engine_packages(optional).map_err(FixtureError::ResolveProfile)
}

pub(crate) fn active_engine_profile() -> Result<Option<ResolvedEnginePackages>, FixtureError> {
    match std::env::var(ACACIA_ENGINE_PROFILE) {
        Ok(value) if value.trim().is_empty() => Ok(None),
        Ok(value) => parse_engine_profile(&value).map(Some),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(error) => Err(FixtureError::ReadProfileEnv(error)),
    }
}

fn push_unique(features: &mut Vec<String>, feature: &str) {
    if !features.iter().any(|existing| existing == feature) {
        features.push(feature.to_owned());
    }
}

/// Builds one fixture row in the shared folder and copies its executable to
/// the path its consumers read.
pub fn stage_fixture(args: Vec<String>) -> Result<(), FixtureError> {
    let fixture = match args.as_slice() {
        [name] => Fixture::named(name),
        _ => None,
    }
    .ok_or(FixtureError::InvalidFixtureArg { received: args })?;
    let root = acacia_dev_support::workspace_root()?;
    let executable = fixture.build(&root)?;
    publish_executable(fixture.executable.label, &executable, &root.join(fixture.published))?;
    require_produced(&root, fixture.published, ArtifactKind::Executable)?;
    Ok(())
}

#[cfg(test)]
#[path = "tests/fixtures/mod.rs"]
mod tests;
