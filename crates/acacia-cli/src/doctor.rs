use std::{
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

use serde::Serialize;

use crate::{error::CliError, manifest::ProjectManifest};

#[derive(Serialize)]
struct Diagnostic {
    name: String,
    required: bool,
    available: bool,
    detail: String,
    duration_ms: f64,
}

pub fn cmd_doctor(project: Option<&Path>, json: bool) -> Result<(), CliError> {
    let _span = tracing::info_span!(target: "acacia::cli", "doctor").entered();
    let started = Instant::now();
    let current = std::env::current_dir()?;
    let project = project.or_else(|| current.join("acacia.toml").is_file().then_some(current.as_path()));
    let mut checks = Vec::new();
    let mut managed = false;
    if let Some(project) = project {
        let project_started = Instant::now();
        let manifest = ProjectManifest::load(project);
        managed = project.join("assets/scripts/csharp").is_dir()
            || manifest
                .as_ref()
                .is_ok_and(|manifest| manifest.scripting.entry_assembly.is_some());
        checks.push(Diagnostic {
            name: "project".into(),
            required: true,
            available: manifest.is_ok(),
            detail: match manifest {
                Ok(manifest) => format!("{} ({})", manifest.project.name, project.display()),
                Err(error) => error.to_string(),
            },
            duration_ms: project_started.elapsed().as_secs_f64() * 1000.0,
        });
    }
    for (program, required) in [("cargo", true), ("rustc", true)] {
        checks.push(probe(program, required, project.unwrap_or(&current)));
    }
    checks.push(pinned_dotnet(managed));
    checks.push(probe("git", false, project.unwrap_or(&current)));
    let ready = checks.iter().all(|check| !check.required || check.available);
    let duration_ms = started.elapsed().as_secs_f64() * 1000.0;
    if json {
        println!(
            "{}",
            serde_json::json!({
                "ready": ready,
                "duration_ms": duration_ms,
                "host": { "os": std::env::consts::OS, "architecture": std::env::consts::ARCH },
                "checks": checks,
            })
        );
    } else {
        for check in &checks {
            eprintln!(
                "{}: {}{}",
                check.name,
                check.detail,
                if check.required { "" } else { " (optional)" }
            );
        }
    }
    if ready {
        Ok(())
    } else {
        Err(CliError::DoctorChecksFailed)
    }
}

fn pinned_dotnet(required: bool) -> Diagnostic {
    let _span = tracing::info_span!(target: "acacia::cli", "doctor_pinned_dotnet").entered();
    let started = Instant::now();
    let version = acacia_scripting_build::pinned_dotnet_version();
    let (available, detail) = match acacia_scripting_build::find_pinned_dotnet_sdk() {
        Ok(Some(root)) => (true, format!("pinned {version}: provisioned at {}", root.display())),
        Ok(None) => (
            true,
            format!("pinned {version}: not provisioned; the first managed build downloads it"),
        ),
        Err(error) => (false, format!("pinned {version}: {error}")),
    };
    Diagnostic {
        name: "dotnet".into(),
        required,
        available,
        detail,
        duration_ms: started.elapsed().as_secs_f64() * 1000.0,
    }
}

fn probe(program: &str, required: bool, directory: &Path) -> Diagnostic {
    let _span = tracing::info_span!(target: "acacia::cli", "doctor_probe", program).entered();
    let started = Instant::now();
    let mut command = Command::new(program);
    command.arg("--version").current_dir(directory);
    let result = acacia_process_supervisor::run_captured(
        &mut command,
        program,
        Some(Instant::now() + Duration::from_secs(5)),
        &|| false,
    );
    let (available, detail) = match result {
        Ok(output) if output.status.success() => (true, String::from_utf8_lossy(&output.stdout).trim().to_owned()),
        Ok(output) => (
            false,
            format!("{}: {}", output.status, String::from_utf8_lossy(&output.stderr).trim()),
        ),
        Err(error) => (false, error.to_string()),
    };
    Diagnostic {
        name: program.into(),
        required,
        available,
        detail,
        duration_ms: started.elapsed().as_secs_f64() * 1000.0,
    }
}
