use std::{fs, process::Command};

use super::runner_support::{AUTOMATION_ENV, ENVIRONMENT_ENV, TARGET_ENV};

const REJECTION_CHILD_ENV: &str = "ACACIA_ACCEPTANCE_REJECTION_CHILD";

pub(crate) fn is_rejection_child() -> bool {
    std::env::var_os(REJECTION_CHILD_ENV).is_some()
}

pub(crate) fn run() -> Result<(), String> {
    struct Probe {
        name: &'static str,
        automation: Option<&'static str>,
        environment: Option<&'static str>,
        target: Option<&'static str>,
        arguments: &'static [&'static str],
        expected_error: &'static str,
    }

    let probes = [
        Probe {
            name: "invalid-automation",
            automation: Some("automatic"),
            environment: Some("headless"),
            target: None,
            arguments: &[],
            expected_error: "unknown automation mode",
        },
        Probe {
            name: "missing-automation",
            automation: None,
            environment: Some("headless"),
            target: None,
            arguments: &[],
            expected_error: "must select `automated`",
        },
        Probe {
            name: "missing-environment",
            automation: Some("automated"),
            environment: None,
            target: None,
            arguments: &[],
            expected_error: "must select a primary environment",
        },
        Probe {
            name: "manual-automation",
            automation: Some("manual"),
            environment: Some("headless"),
            target: None,
            arguments: &[],
            expected_error: "requires explicit human evidence",
        },
        Probe {
            name: "invalid-environment",
            automation: Some("automated"),
            environment: Some("terminal"),
            target: None,
            arguments: &[],
            expected_error: "unknown acceptance environment",
        },
        Probe {
            name: "runner-filter",
            automation: Some("automated"),
            environment: Some("headless"),
            target: None,
            arguments: &["--tags", "@smoke"],
            expected_error: "runner arguments are not permitted",
        },
        Probe {
            name: "target-outside-platform",
            automation: Some("automated"),
            environment: Some("headless"),
            target: Some("windows"),
            arguments: &[],
            expected_error: "is forbidden outside the platform environment",
        },
        Probe {
            name: "missing-platform-target",
            automation: Some("automated"),
            environment: Some("platform"),
            target: None,
            arguments: &[],
            expected_error: "must select an exact platform target",
        },
        Probe {
            name: "invalid-platform-target",
            automation: Some("automated"),
            environment: Some("platform"),
            target: Some("linux"),
            arguments: &[],
            expected_error: "unknown platform target",
        },
    ];
    let executable = std::env::current_exe()
        .map_err(|error| format!("resolve rejection-control executable: {error}"))?;
    let directory = std::env::temp_dir().join(format!(
        "acacia-acceptance-rejection-controls-{}",
        std::process::id()
    ));
    if directory.exists() {
        fs::remove_dir_all(&directory).map_err(|error| {
            format!(
                "remove stale rejection-control directory {}: {error}",
                directory.display()
            )
        })?;
    }
    fs::create_dir(&directory).map_err(|error| {
        format!(
            "create rejection-control directory {}: {error}",
            directory.display()
        )
    })?;

    let result = probes.into_iter().try_for_each(|probe| {
        let evidence = directory.join(format!("{}.evidence", probe.name));
        fs::write(&evidence, "forged preseeded passing evidence").map_err(|error| {
            format!(
                "preseed rejection-control evidence {}: {error}",
                evidence.display()
            )
        })?;
        let mut command = Command::new(&executable);
        command
            .env(REJECTION_CHILD_ENV, "1")
            .env(acacia_acceptance::EVIDENCE_ENV, &evidence)
            .env_remove(AUTOMATION_ENV)
            .env_remove(ENVIRONMENT_ENV)
            .env_remove(TARGET_ENV)
            .args(probe.arguments);
        if let Some(automation) = probe.automation {
            command.env(AUTOMATION_ENV, automation);
        }
        if let Some(environment) = probe.environment {
            command.env(ENVIRONMENT_ENV, environment);
        }
        if let Some(target) = probe.target {
            command.env(TARGET_ENV, target);
        }
        let output = command
            .output()
            .map_err(|error| format!("run rejection control `{}`: {error}", probe.name))?;
        if output.status.success() {
            return Err(format!(
                "rejection control `{}` unexpectedly succeeded",
                probe.name
            ));
        }
        if evidence.exists() {
            return Err(format!(
                "rejection control `{}` retained preseeded evidence {}",
                probe.name,
                evidence.display()
            ));
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !stderr.contains(probe.expected_error) {
            return Err(format!(
                "rejection control `{}` emitted unexpected stderr: {stderr}",
                probe.name
            ));
        }
        Ok(())
    });
    fs::remove_dir_all(&directory).map_err(|error| {
        format!(
            "remove rejection-control directory {}: {error}",
            directory.display()
        )
    })?;
    result
}
