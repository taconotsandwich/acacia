use std::path::{Path, PathBuf};
use std::time::Instant;

use clap::Args;
use serde::Serialize;

use crate::{
    error::CliError,
    manifest::ProjectManifest,
    validate_node::{NodeValidator, find_enclosing_project_root, project_enabled_packages},
    watch::{Input, project_inputs, rerun_on_change},
};

#[derive(Debug, Args)]
pub struct CheckArgs {
    /// Node file or directory to check; use - for staged contents on stdin.
    pub path: Option<PathBuf>,
    /// Project to check when no path is provided.
    #[arg(long, default_value = ".")]
    pub project: PathBuf,
    /// Diagnostic label for a file or stdin.
    #[arg(long, requires = "path")]
    pub path_label: Option<String>,
    /// Return a structured report on stdout.
    #[arg(long)]
    pub json: bool,
    /// Check again whenever the inputs change, until Ctrl-C.
    #[arg(long)]
    pub watch: bool,
    /// DLC catalog to validate against the base catalog.
    #[cfg(feature = "build")]
    #[arg(long, requires = "against", conflicts_with_all = ["path", "path_label"])]
    pub dlc: Option<PathBuf>,
    /// Base catalog for DLC validation.
    #[cfg(feature = "build")]
    #[arg(long, requires = "dlc")]
    pub against: Option<PathBuf>,
}

#[derive(Default, Serialize)]
struct CheckReport {
    checked: usize,
    errors: Vec<String>,
    duration_ms: f64,
}

pub fn cmd_check(args: CheckArgs) -> Result<(), CliError> {
    let _span = tracing::info_span!(target: "acacia::cli", "check").entered();
    let started = Instant::now();
    if args.watch {
        return rerun_on_change(&watched_inputs(&args)?);
    }
    let mut report = CheckReport::default();
    #[cfg(feature = "build")]
    if let (Some(dlc), Some(base)) = (&args.dlc, &args.against) {
        match acacia_build::validate_dlc(dlc, base) {
            Ok(errors) => report.errors.extend(errors.into_iter().map(|error| error.to_string())),
            Err(error) => report.errors.push(error.to_string()),
        }
        report.checked = 1;
        report.duration_ms = started.elapsed().as_secs_f64() * 1000.0;
        return finish(report, args.json);
    }
    let validator = NodeValidator::new();
    match args.path.as_deref() {
        None => check_project(&args.project, &validator, &mut report),
        Some(path) if path.is_dir() => {
            if is_project_root(path) {
                check_project(path, &validator, &mut report);
            } else {
                let project_root = find_enclosing_project_root(path);
                let enabled_packages = project_root.as_deref().and_then(project_enabled_packages);
                if let Err(error) = check_nodes(
                    path,
                    &validator,
                    project_root.as_deref(),
                    enabled_packages.as_deref(),
                    &mut report,
                ) {
                    report.errors.push(format!("{}: {error}", path.display()));
                }
            }
        }
        Some(path) => {
            let project_root = if path == Path::new("-") {
                args.project.join("acacia.toml").is_file().then(|| args.project.clone())
            } else {
                find_enclosing_project_root(path)
            };
            let enabled_packages = project_root.as_deref().and_then(project_enabled_packages);
            record_file(
                &mut report,
                validator.validate_file_issues(
                    path,
                    args.path_label.as_deref(),
                    project_root.as_deref(),
                    enabled_packages.as_deref(),
                ),
            );
        }
    }
    report.duration_ms = started.elapsed().as_secs_f64() * 1000.0;
    finish(report, args.json)
}

fn is_project_root(path: &Path) -> bool {
    path.join("acacia.toml").is_file() || path.join("assets").is_dir()
}

fn watched_inputs(args: &CheckArgs) -> Result<Vec<Input>, CliError> {
    let file = |path: &Path| Input::File(std::path::absolute(path).unwrap_or_else(|_| path.into()));
    #[cfg(feature = "build")]
    if let (Some(dlc), Some(base)) = (&args.dlc, &args.against) {
        return Ok(vec![file(dlc), file(base)]);
    }
    match args.path.as_deref() {
        None => Ok(project_inputs(&args.project)),
        Some(path) if path == Path::new("-") => Err(CliError::Other(
            "--watch needs files to watch, and stdin is not one".to_string(),
        )),
        Some(path) if path.is_dir() && is_project_root(path) => Ok(project_inputs(path)),
        Some(path) if path.is_dir() => Ok(vec![Input::Tree(
            std::path::absolute(path).unwrap_or_else(|_| path.into()),
        )]),
        Some(path) => Ok(vec![file(path)]),
    }
}

fn check_project(root: &Path, validator: &NodeValidator, report: &mut CheckReport) {
    let enabled_packages = match ProjectManifest::load(root) {
        Ok(manifest) => match manifest.resolve_engine_packages() {
            Ok(packages) => {
                let enabled = packages.enabled().to_vec();
                record(report, validator.validate_compiled_packages(&enabled));
                Some(enabled)
            }
            Err(error) => {
                record(report, Err(error.into()));
                None
            }
        },
        Err(error) => {
            record(report, Err(error.into()));
            None
        }
    };
    let assets = root.join("assets");
    if assets.exists()
        && let Err(error) = check_nodes(&assets, validator, Some(root), enabled_packages.as_deref(), report)
    {
        report.errors.push(format!("{}: {error}", assets.display()));
    }
}

fn check_nodes(
    directory: &Path,
    validator: &NodeValidator,
    project_root: Option<&Path>,
    enabled_packages: Option<&[String]>,
    report: &mut CheckReport,
) -> Result<(), std::io::Error> {
    let mut entries = std::fs::read_dir(directory)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let file_type = entry.file_type()?;
        let path = entry.path();
        if file_type.is_dir() {
            check_nodes(&path, validator, project_root, enabled_packages, report)?;
        } else if file_type.is_file() && path.extension().is_some_and(|ext| ext == "acacia") {
            record_file(
                report,
                validator.validate_file_issues(&path, None, project_root, enabled_packages),
            );
        }
    }
    Ok(())
}

fn record(report: &mut CheckReport, result: Result<(), CliError>) {
    report.checked += 1;
    if let Err(error) = result {
        report.errors.push(error.to_string());
    }
}

fn record_file(report: &mut CheckReport, result: Result<Vec<String>, CliError>) {
    report.checked += 1;
    match result {
        Ok(issues) => report.errors.extend(issues),
        Err(error) => report.errors.push(error.to_string()),
    }
}

fn finish(report: CheckReport, json: bool) -> Result<(), CliError> {
    if json {
        println!(
            "{}",
            serde_json::to_string(&report).map_err(|error| CliError::Other(error.to_string()))?
        );
    }
    if report.errors.is_empty() {
        if !json {
            eprintln!("checked {} input(s)", report.checked);
        }
        Ok(())
    } else {
        Err(CliError::Other(report.errors.join("\n")))
    }
}
