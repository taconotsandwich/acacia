use std::path::{Path, PathBuf};
use std::time::Instant;

use clap::Args;
use serde::Serialize;

use crate::{
    error::CliError,
    manifest::ProjectManifest,
    validate_node::cmd_validate_node,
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
    let path = args.path.as_deref().unwrap_or(&args.project);
    if path.is_dir() {
        check_project(path, &mut report);
    } else {
        record(&mut report, cmd_validate_node(path, args.path_label.as_deref()));
    }
    report.duration_ms = started.elapsed().as_secs_f64() * 1000.0;
    finish(report, args.json)
}

fn watched_inputs(args: &CheckArgs) -> Result<Vec<Input>, CliError> {
    let file = |path: &Path| Input::File(std::path::absolute(path).unwrap_or_else(|_| path.into()));
    #[cfg(feature = "build")]
    if let (Some(dlc), Some(base)) = (&args.dlc, &args.against) {
        return Ok(vec![file(dlc), file(base)]);
    }
    let path = args.path.as_deref().unwrap_or(&args.project);
    if path == Path::new("-") {
        return Err(CliError::Other(
            "--watch needs files to watch, and stdin is not one".to_string(),
        ));
    }
    Ok(if path.is_dir() {
        project_inputs(path)
    } else {
        vec![file(path)]
    })
}

fn check_project(root: &Path, report: &mut CheckReport) {
    record(report, ProjectManifest::load(root).map(|_| ()).map_err(Into::into));
    let assets = root.join("assets");
    if assets.exists()
        && let Err(error) = check_nodes(&assets, report)
    {
        report.errors.push(format!("{}: {error}", assets.display()));
    }
}

fn check_nodes(directory: &Path, report: &mut CheckReport) -> Result<(), std::io::Error> {
    let mut entries = std::fs::read_dir(directory)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let file_type = entry.file_type()?;
        let path = entry.path();
        if file_type.is_dir() {
            check_nodes(&path, report)?;
        } else if file_type.is_file() && path.extension().is_some_and(|ext| ext == "acacia") {
            record(report, cmd_validate_node(&path, None));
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
