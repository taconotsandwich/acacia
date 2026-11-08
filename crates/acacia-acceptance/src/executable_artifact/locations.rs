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
    pub(crate) fn read(get: impl Fn(&str) -> Option<OsString>) -> Self {
        let paths = ExecutableRole::ALL
            .into_iter()
            .filter_map(|role| {
                get(role.environment_variable()).map(|value| (role, PathBuf::from(value)))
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

    pub(crate) fn capture(
        &self,
        role: ExecutableRole,
    ) -> Result<RequiredExecutableArtifact, ExecutableArtifactError> {
        let path = self
            .path(role)
            .ok_or(ExecutableArtifactError::EnvironmentMissing {
                role,
                variable: role.environment_variable(),
            })?;
        RequiredExecutableArtifact::capture(role, path.to_path_buf())
    }
}
