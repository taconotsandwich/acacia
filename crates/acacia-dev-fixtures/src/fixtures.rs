use std::{
    path::{Path, PathBuf},
    process::Command,
};

use crate::acceptance_artifacts::ACCEPTANCE_TEST_WORKER;
use crate::import_artifacts::{IMPORT_FIXTURE_WORKER, IMPORT_FIXTURE_WORKER_BUILD_ARGS};
use crate::target_device_artifacts::ACCEPTANCE_TARGET_DEVICE_RUNNER;
use crate::test_artifacts::{
    CargoArtifactSelector, capture_cargo_artifacts, contained, publish_executable,
};
use acacia_dev_support::workspace_artifacts::{ArtifactKind, require_produced};

/// The one build folder of every fixture executable. The rows build other
/// packages and features into it, but each names its own executable, so no
/// row's build replaces another row's.
pub const FIXTURE_TARGET: &str = "target/acacia-dev/fixtures";
// Fixture executables are captured under the acceptance size cap, which measures
// a shipped-shaped binary, without debug info or static symbol tables.
pub const FIXTURE_DEBUGINFO_ENV: &str = "CARGO_PROFILE_DEV_DEBUG";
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

const PLAY_CHILD_FIXTURE: &str = "target/acacia-dev/play-child-fixture/debug/acacia-play-child";
const CONTROLLED_PLAY_CHILD_FIXTURE: &str =
    "target/acacia-dev/controlled-play-child-fixture/debug/examples/controlled-play-child";

/// One fixture executable: the cargo build that makes it in [`FIXTURE_TARGET`],
/// and the path its consumers read, where its step copies it.
pub struct Fixture {
    pub name: &'static str,
    args: &'static [&'static str],
    executable: CargoArtifactSelector<'static>,
    pub published: &'static str,
}

pub const IMPORT_WORKER: Fixture = Fixture {
    name: "import-worker",
    args: IMPORT_FIXTURE_WORKER_BUILD_ARGS,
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
    executable: binary("acceptance Acacia CLI", &["acacia"]),
    published: ACCEPTANCE_ACACIA_CLI,
};
pub const EDITOR_UI_DRIVER: Fixture = Fixture {
    name: "editor-ui-driver",
    args: &[
        "build",
        "-p",
        "acacia-editor-ui",
        "--example",
        "hierarchy-driver",
    ],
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
    executable: binary("target-device runner", &["acacia-target-device-runner"]),
    published: ACCEPTANCE_TARGET_DEVICE_RUNNER,
};

pub const FIXTURES: [&Fixture; 7] = [
    &IMPORT_WORKER,
    &PLAY_CHILD,
    &CONTROLLED_PLAY_CHILD,
    &ACACIA_CLI,
    &EDITOR_UI_DRIVER,
    &TEST_WORKER,
    &TARGET_DEVICE_RUNNER,
];

const fn binary(
    label: &'static str,
    target_names: &'static [&'static str],
) -> CargoArtifactSelector<'static> {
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

    /// The build its step runs.
    pub fn build_args(&self) -> Vec<&'static str> {
        let mut args = self.args.to_vec();
        args.extend(["--locked", "--target-dir", FIXTURE_TARGET]);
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
        let label = self.executable.label;
        let mut command = Command::new("cargo");
        command
            .current_dir(root)
            .envs(self.build_env())
            .args(self.build_args())
            .arg("--message-format=json-render-diagnostics");
        let artifacts = capture_cargo_artifacts(label, &self.executable, &mut command)?;
        let [artifact] = <[PathBuf; 1]>::try_from(artifacts.into_iter().collect::<Vec<_>>())
            .map_err(|artifacts| {
                format!("{label} build reported {} executables", artifacts.len())
            })?;
        contained(&artifact, &root.join(FIXTURE_TARGET), label)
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
    publish_executable(
        fixture.executable.label,
        &executable,
        &root.join(fixture.published),
    )?;
    require_produced(&root, fixture.published, ArtifactKind::Executable)
}

#[cfg(test)]
#[path = "tests/fixtures/mod.rs"]
mod tests;
