use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

use super::{Step, StepRunConfig};
use crate::dev_tools::INSTALL_HINT;
use crate::verify::{
    evidence::nextest::{INVENTORY, JUNIT},
    process::run_captured_command,
};

pub(super) struct NextestRun {
    directory: PathBuf,
    configuration: PathBuf,
    _temporary: Option<tempfile::TempDir>,
}

impl NextestRun {
    pub(super) fn directory(&self) -> &Path {
        &self.directory
    }

    pub(super) fn prepare(
        step: &Step,
        root: &Path,
        config: &StepRunConfig<'_>,
        started: Instant,
    ) -> Result<Self, String> {
        let mut source = fs::read_to_string(root.join(".config/nextest.toml"))
            .map_err(|error| format!("read nextest profile: {error}"))?
            .parse::<toml_edit::DocumentMut>()
            .map_err(|error| format!("parse nextest profile: {error}"))?;
        let version = source["nextest-version"]
            .as_str()
            .ok_or("nextest profile is missing its exact version pin")?
            .to_owned();
        let mut version_command = step.create_command(root)?;
        version_command.args(["nextest", "--version"]);
        let output = run_captured_command(
            &mut version_command,
            None,
            config.timeout.saturating_sub(started.elapsed()),
        )
        .map_err(|error| format!("check nextest version: {error}; {INSTALL_HINT}"))?;
        let observed = String::from_utf8_lossy(&output.stdout);
        if !output.status.success()
            || observed.split_whitespace().take(2).collect::<Vec<_>>()
                != ["cargo-nextest", version.as_str()]
        {
            return Err(format!(
                "cargo-nextest {version} is required; {INSTALL_HINT}; observed: {observed}"
            ));
        }
        let prefix = format!("{}-nextest-", step.id.as_str());
        let mut builder = tempfile::Builder::new();
        builder.prefix(&prefix);
        let temporary = match config.log_dir {
            Some(directory) => {
                fs::create_dir_all(directory)
                    .map_err(|error| format!("create nextest log directory: {error}"))?;
                builder.tempdir_in(directory)
            }
            None => builder.tempdir(),
        }
        .map_err(|error| format!("create fresh nextest evidence directory: {error}"))?;
        let directory = temporary
            .path()
            .canonicalize()
            .map_err(|error| error.to_string())?;
        let temporary = if config.log_dir.is_some() {
            let _ = temporary.keep();
            None
        } else {
            Some(temporary)
        };
        let directory_text = directory
            .to_str()
            .ok_or("nextest evidence path must be UTF-8")?;
        source["store"]["dir"] = toml_edit::value(directory_text);
        let configuration = directory.join("nextest.toml");
        fs::write(&configuration, source.to_string()).map_err(|error| error.to_string())?;
        let run = Self {
            directory,
            configuration,
            _temporary: temporary,
        };
        let mut listing = step.create_command(root)?;
        run.configure(&mut listing, step, "list");
        let output = run_captured_command(
            &mut listing,
            None,
            config.timeout.saturating_sub(started.elapsed()),
        )
        .map_err(|error| format!("list nextest inventory: {error}"))?;
        fs::write(run.directory.join("list.stderr.log"), &output.stderr)
            .map_err(|error| error.to_string())?;
        fs::write(run.directory.join(INVENTORY), &output.stdout)
            .map_err(|error| error.to_string())?;
        if !output.status.success() {
            return Err(format!(
                "nextest inventory failed: {}; {}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        Ok(run)
    }

    pub(super) fn configure(&self, command: &mut Command, step: &Step, action: &str) {
        command
            .args(["nextest", action, "--config-file"])
            .arg(&self.configuration)
            .args([
                "--profile",
                "acacia",
                "--user-config-file",
                "none",
                "--ignore-default-filter",
            ]);
        if action == "run" {
            command.args([
                "--retries",
                "0",
                "--no-fail-fast",
                "--no-tests",
                "fail",
                "--test-threads",
                "1",
            ]);
        } else {
            command.args(["--message-format", "json"]);
        }
        command.args(&step.args[2..]);
    }

    pub(super) fn artifacts(&self) -> Result<Vec<(&'static str, Vec<u8>)>, String> {
        [
            (INVENTORY, self.directory.join(INVENTORY)),
            (JUNIT, self.directory.join("acacia/junit.xml")),
        ]
        .into_iter()
        .map(|(name, path)| {
            fs::read(&path)
                .map(|bytes| (name, bytes))
                .map_err(|error| format!("read nextest evidence {}: {error}", path.display()))
        })
        .collect()
    }
}

#[cfg(test)]
#[path = "../../tests/verify/step/nextest.rs"]
mod tests;
