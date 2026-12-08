use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use super::{ExecutableArtifactError, ExecutableRole, RequiredExecutableArtifact};

/// Where each reviewed executable was configured, read once when the scenario
/// resources are created and handed to every adapter that captures one.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct ExecutableLocations {
    paths: Vec<(ExecutableRole, PathBuf)>,
}

impl ExecutableLocations {
    /// Reads each role's configured path. Lib tests run from a checkout, so
    /// there a role the environment leaves unset resolves to the fixture its
    /// `acacia-dev-fixtures` step publishes in that checkout, with an existing
    /// fixture directory resolved to its canonical path and a missing one left
    /// as the joined path for capture to reject.
    pub(crate) fn read(get: impl Fn(&str) -> Option<OsString>) -> Self {
        let paths = ExecutableRole::ALL
            .into_iter()
            .filter_map(|role| {
                let configured = get(role.environment_variable()).map(PathBuf::from);
                #[cfg(test)]
                let configured = configured.or_else(|| repository_fixture(role));
                configured.map(|path| (role, path))
            })
            .collect();
        Self { paths }
    }

    #[cfg(test)]
    pub(crate) fn with(mut self, role: ExecutableRole, path: impl Into<PathBuf>) -> Self {
        self.paths.retain(|(configured, _)| *configured != role);
        self.paths.push((role, path.into()));
        self
    }

    pub(crate) fn path(&self, role: ExecutableRole) -> Option<&Path> {
        self.paths
            .iter()
            .find(|(configured, _)| *configured == role)
            .map(|(_, path)| path.as_path())
    }

    pub(crate) fn capture(&self, role: ExecutableRole) -> Result<RequiredExecutableArtifact, ExecutableArtifactError> {
        let path = self.path(role).ok_or(ExecutableArtifactError::EnvironmentMissing {
            role,
            variable: role.environment_variable(),
        })?;
        RequiredExecutableArtifact::capture(role, path.to_path_buf())
    }
}

/// Where `acacia-dev-fixtures` publishes `role`'s fixture, relative to the
/// repository root: the directory the step runner and the acceptance recipes
/// point the role's variable into.
#[cfg(test)]
pub(crate) const fn repository_fixture_directory(role: ExecutableRole) -> Option<&'static str> {
    match role {
        ExecutableRole::AcaciaCli => Some("target/acacia-dev/acceptance-cli/debug"),
        ExecutableRole::AcceptanceTest => Some("target/acacia-dev/acceptance-test-worker"),
        ExecutableRole::ImportWorker => Some("target/acacia-dev/import-fixture-worker/debug"),
        ExecutableRole::EditorUiDriver => Some("target/acacia-dev/acceptance-editor-driver/debug/examples"),
        ExecutableRole::Dotnet | ExecutableRole::WasmBindgen | ExecutableRole::TargetDeviceRunner => None,
    }
}

#[cfg(test)]
fn repository_fixture(role: ExecutableRole) -> Option<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .ok()?;
    repository_fixture_in(&root, role)
}

#[cfg(test)]
pub(crate) fn repository_fixture_in(root: &Path, role: ExecutableRole) -> Option<PathBuf> {
    let directory = repository_fixture_directory(role)?;
    let joined = root.join(directory);
    let resolved = joined.canonicalize().unwrap_or(joined);
    Some(resolved.join(role.file_name()))
}

/// The acceptance-test worker a lib test hosts: the configured one, else the
/// checkout's `test-worker` fixture, these lib tests built without debuginfo.
/// The running test binary is not hosted, as its debuginfo can put it over
/// the executable capture cap.
#[cfg(test)]
pub(crate) fn acceptance_test_worker() -> PathBuf {
    ExecutableLocations::read(|name| std::env::var_os(name))
        .path(ExecutableRole::AcceptanceTest)
        .map(Path::to_path_buf)
        .unwrap()
}
