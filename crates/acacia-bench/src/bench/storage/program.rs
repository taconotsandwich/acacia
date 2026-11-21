use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub(in crate::bench) enum Value {
    Text(String),
    Path { path: PathBuf },
    Paths { paths: BTreeMap<String, PathBuf> },
    Template { parts: Vec<Value> },
}
impl From<String> for Value {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}
impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::Text(value.into())
    }
}
impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            self.render()
                .map_err(|_| std::fmt::Error)?
                .to_string_lossy()
        )
    }
}
impl Value {
    pub(in crate::bench) fn path(path: impl Into<PathBuf>) -> Self {
        Self::Path { path: path.into() }
    }
    pub(in crate::bench) fn render(&self) -> Result<OsString, String> {
        Ok(match self {
            Self::Text(text) => text.into(),
            Self::Path { path } => path.as_os_str().into(),
            Self::Paths { paths } => serde_json::to_string(paths)
                .map_err(|error| format!("serialize benchmark sample paths: {error}"))?
                .into(),
            Self::Template { parts } => {
                let mut result = OsString::new();
                for part in parts {
                    result.push(part.render()?);
                }
                result
            }
        })
    }
    pub(in crate::bench) fn relocate(&mut self, source: &Path, destination: &Path) {
        match self {
            Self::Path { path } => *path = remap(path, source, destination),
            Self::Paths { paths } => {
                for path in paths.values_mut() {
                    *path = remap(path, source, destination);
                }
            }
            Self::Template { parts } => {
                for part in parts {
                    part.relocate(source, destination);
                }
            }
            Self::Text(_) => {}
        }
    }
    pub(in crate::bench) fn output_template(text: &str, output: &Path) -> Self {
        let mut parts = Vec::new();
        for (index, text) in text.split("{output}").enumerate() {
            if index > 0 {
                parts.push(Self::path(output));
            }
            if !text.is_empty() {
                parts.push(Self::Text(text.into()));
            }
        }
        Self::Template { parts }
    }
}
pub(in crate::bench) fn remap(path: &Path, source: &Path, destination: &Path) -> PathBuf {
    path.strip_prefix(source).map_or_else(
        |_| path.to_path_buf(),
        |relative| {
            if relative.as_os_str().is_empty() {
                destination.to_path_buf()
            } else {
                destination.join(relative)
            }
        },
    )
}
impl super::Program {
    pub(in crate::bench) fn relocate(&self, source: &Path, destination: &Path) -> Self {
        let mut program = self.clone();
        program.executable = remap(&program.executable, source, destination);
        program.working_directory = remap(&program.working_directory, source, destination);
        for value in &mut program.arguments {
            value.relocate(source, destination);
        }
        for value in program.environment.values_mut() {
            value.relocate(source, destination);
        }
        program
    }
    pub(in crate::bench) fn configure(&self, command: &mut Command) -> Result<(), String> {
        for argument in &self.arguments {
            command.arg(argument.render()?);
        }
        for (name, value) in &self.environment {
            command.env(name, value.render()?);
        }
        command.current_dir(&self.working_directory);
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/bench/storage/program.rs"]
mod tests;
