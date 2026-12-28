use std::path::{Path, PathBuf};
use std::time::Instant;

use acacia_editor_protocol::{jobs::duration_ms, routes::api};
use clap::Args;
use serde::{Deserialize, Serialize};

use crate::{
    error::CliError,
    manifest::ProjectManifest,
    routes::{self, RouteCall, RouteReport, path_for_worker},
    validate_node::{
        NodeCheckContext, NodeValidator, find_enclosing_project_root, has_project_manifest_or_legacy,
        project_enabled_packages,
    },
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

/// The arguments of the check route.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
struct CheckArguments {
    path: Option<PathBuf>,
    source: Option<String>,
    path_label: Option<String>,
    dlc: Option<PathBuf>,
    against: Option<PathBuf>,
}

#[derive(Default, Deserialize, Serialize)]
struct CheckReport {
    checked: usize,
    errors: Vec<String>,
    duration_ms: f64,
}

pub fn cmd_check(args: CheckArgs) -> Result<(), CliError> {
    if args.watch {
        return rerun_on_change(&watched_inputs(&args)?);
    }
    let json = args.json;
    let mut project = Some(args.project);
    let mut arguments = CheckArguments {
        path_label: args.path_label,
        #[cfg(feature = "build")]
        dlc: args.dlc,
        #[cfg(feature = "build")]
        against: args.against,
        ..Default::default()
    };
    match args.path {
        None => {}
        // Read here, where Ctrl-C still ends a wait for input at once.
        Some(path) if path == Path::new("-") => {
            let mut report = CheckReport::default();
            match std::io::read_to_string(std::io::stdin()) {
                Ok(source) => arguments.source = Some(source),
                Err(error) => {
                    record(&mut report, Err(error.into()));
                    print_report(&report, json)?;
                    return Err(CliError::ValidationIssues { issues: report.errors });
                }
            }
            project = project.filter(|project| has_project_manifest_or_legacy(project));
        }
        Some(path) if path.is_dir() && is_project_root(&path) => project = Some(path),
        Some(path) => {
            project = find_enclosing_project_root(&path);
            arguments.path = Some(path);
        }
    }
    let for_editor = match &project {
        Some(project) => arguments.clone().for_worker(project)?,
        None => arguments.clone(),
    };
    routes::run_in_foreground_with(
        api::PROJECT_CHECK,
        project.as_deref(),
        serde_json::to_value(arguments)?,
        serde_json::to_value(for_editor)?,
    )?
    .finish(|value| print_report(&serde_json::from_value(value)?, json))
}

impl CheckArguments {
    /// These arguments for a worker in `project`. Diagnostics of one file still
    /// name it as it was typed.
    fn for_worker(self, project: &Path) -> std::io::Result<Self> {
        let of_worker = |path: Option<PathBuf>| path.map(|path| path_for_worker(project, &path)).transpose();
        let typed = self.path.as_ref().filter(|path| !path.is_dir());
        let path_label = self.path_label.or_else(|| typed.map(|path| path.display().to_string()));
        Ok(Self {
            path: of_worker(self.path)?,
            path_label,
            dlc: of_worker(self.dlc)?,
            against: of_worker(self.against)?,
            source: self.source,
        })
    }
}

fn print_report(report: &CheckReport, json: bool) -> Result<(), CliError> {
    if json {
        println!("{}", serde_json::to_string(report)?);
    } else if report.errors.is_empty() {
        eprintln!("checked {} input(s)", report.checked);
    }
    Ok(())
}

/// The check route.
pub(crate) fn run(call: &RouteCall) -> Result<RouteReport, CliError> {
    let _span = tracing::info_span!(target: "acacia::cli", "check").entered();
    let started = Instant::now();
    let CheckArguments {
        path,
        source,
        path_label,
        dlc,
        against,
    } = serde_json::from_value(call.arguments.clone())?;
    let validator = NodeValidator::new();
    let packages = || call.project.and_then(project_enabled_packages);
    let mut report = CheckReport::default();
    match (path, source, dlc, against) {
        (None, None, None, None) => {
            let project = call.project.ok_or(CliError::CheckInput)?;
            check_project(project, &validator, call, &mut report);
        }
        (Some(path), None, None, None) if path.is_dir() => {
            let ignore = load_check_ignore(call.project, &mut report);
            let store = open_check_store(call.project);
            let enabled = packages();
            let context = NodeCheckContext {
                project_root: call.project,
                enabled_packages: enabled.as_deref(),
                ignore: ignore.as_ref(),
                asset_registry: store.as_ref().map(acacia_asset::ProjectImportStore::registry),
            };
            if let Err(error) = check_nodes(&path, &validator, context, call, &mut report) {
                report.errors.push(format!("{}: {error}", path.display()));
            }
        }
        (Some(path), None, None, None) => {
            let ignore = load_check_ignore(call.project, &mut report);
            let store = open_check_store(call.project);
            let enabled = packages();
            let context = NodeCheckContext {
                project_root: call.project,
                enabled_packages: enabled.as_deref(),
                ignore: ignore.as_ref(),
                asset_registry: store.as_ref().map(acacia_asset::ProjectImportStore::registry),
            };
            record_file(
                &mut report,
                validator.validate_file_issues(&path, path_label.as_deref(), context),
            );
        }
        (None, Some(source), None, None) => {
            let ignore = load_check_ignore(call.project, &mut report);
            let store = open_check_store(call.project);
            let enabled = packages();
            let context = NodeCheckContext {
                project_root: call.project,
                enabled_packages: enabled.as_deref(),
                ignore: ignore.as_ref(),
                asset_registry: store.as_ref().map(acacia_asset::ProjectImportStore::registry),
            };
            record_file(
                &mut report,
                validator.validate_source_issues(&source, path_label.as_deref().unwrap_or("-"), context),
            );
        }
        (None, None, Some(dlc), Some(base)) => check_dlc(&dlc, &base, &mut report)?,
        _ => return Err(CliError::CheckInput),
    }
    if call.is_cancelled() {
        return Err(CliError::Cancelled);
    }
    report.duration_ms = duration_ms(started.elapsed());
    Ok(RouteReport {
        value: serde_json::to_value(&report)?,
        failure: (!report.errors.is_empty()).then_some(CliError::ValidationIssues { issues: report.errors }),
    })
}

#[cfg(feature = "build")]
fn check_dlc(dlc: &Path, base: &Path, report: &mut CheckReport) -> Result<(), CliError> {
    match acacia_build::validate_dlc(dlc, base) {
        Ok(errors) => report.errors.extend(errors.into_iter().map(|error| error.to_string())),
        Err(error) => report.errors.push(error.to_string()),
    }
    report.checked = 1;
    Ok(())
}

#[cfg(not(feature = "build"))]
fn check_dlc(_dlc: &Path, _base: &Path, _report: &mut CheckReport) -> Result<(), CliError> {
    Err(CliError::DlcCheckUnsupported)
}

fn is_project_root(path: &Path) -> bool {
    has_project_manifest_or_legacy(path) || path.join("assets").is_dir()
}

fn watched_inputs(args: &CheckArgs) -> Result<Vec<Input>, CliError> {
    let file = |path: &Path| Input::File(std::path::absolute(path).unwrap_or_else(|_| path.into()));
    #[cfg(feature = "build")]
    if let (Some(dlc), Some(base)) = (&args.dlc, &args.against) {
        return Ok(vec![file(dlc), file(base)]);
    }
    match args.path.as_deref() {
        None => Ok(project_inputs(&args.project)),
        Some(path) if path == Path::new("-") => Err(CliError::WatchRequiresFiles),
        Some(path) if path.is_dir() && is_project_root(path) => Ok(project_inputs(path)),
        Some(path) if path.is_dir() => Ok(vec![Input::Tree(
            std::path::absolute(path).unwrap_or_else(|_| path.into()),
        )]),
        Some(path) => Ok(vec![file(path)]),
    }
}

fn check_project(root: &Path, validator: &NodeValidator, call: &RouteCall, report: &mut CheckReport) {
    let ignore = load_check_ignore(Some(root), report);
    let enabled_packages = match ProjectManifest::load(root) {
        Ok(manifest) => {
            if let Some(rules) = ignore.as_ref() {
                for (kind, world) in [
                    ("startup world", manifest.build.startup_world.as_deref()),
                    ("server startup world", manifest.build.server_startup_world.as_deref()),
                ] {
                    if let Some(world) = world
                        && rules.is_ignored(&root.join(world), false)
                    {
                        report.checked += 1;
                        report
                            .errors
                            .push(format!("{kind} '{world}' is ignored by .acaciaignore"));
                    }
                }
            }
            match manifest.resolve_engine_packages() {
                Ok(packages) => {
                    let enabled = packages.enabled().to_vec();
                    record(report, validator.validate_compiled_packages(&enabled));
                    Some(enabled)
                }
                Err(error) => {
                    record(report, Err(error.into()));
                    None
                }
            }
        }
        Err(error) => {
            record(report, Err(error.into()));
            None
        }
    };
    let store = open_check_store(Some(root));
    let assets = root.join("assets");
    let context = NodeCheckContext {
        project_root: Some(root),
        enabled_packages: enabled_packages.as_deref(),
        ignore: ignore.as_ref(),
        asset_registry: store.as_ref().map(acacia_asset::ProjectImportStore::registry),
    };
    if assets.exists()
        && !ignore.as_ref().is_some_and(|ignore| ignore.is_ignored(&assets, true))
        && let Err(error) = check_nodes(&assets, validator, context, call, report)
    {
        report.errors.push(format!("{}: {error}", assets.display()));
    }
}

fn open_check_store(project_root: Option<&Path>) -> Option<acacia_asset::ProjectImportStore> {
    project_root.and_then(|root| acacia_asset::ProjectImportStore::open(root).ok())
}

fn load_check_ignore(
    project_root: Option<&Path>,
    report: &mut CheckReport,
) -> Option<acacia_project::ignore::ProjectIgnore> {
    let root = project_root?;
    match acacia_project::ignore::ProjectIgnore::load(root) {
        Ok(ignore) => Some(ignore),
        Err(error) => {
            report.checked += 1;
            report.errors.push(error.to_string());
            None
        }
    }
}

/// Check every non-ignored node file under `directory`, until the call is cancelled.
fn check_nodes(
    directory: &Path,
    validator: &NodeValidator,
    context: NodeCheckContext<'_>,
    call: &RouteCall,
    report: &mut CheckReport,
) -> Result<(), std::io::Error> {
    let mut entries = std::fs::read_dir(directory)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        if call.is_cancelled() {
            break;
        }
        let file_type = entry.file_type()?;
        let path = entry.path();
        if context
            .ignore
            .is_some_and(|rules| rules.is_ignored(&path, file_type.is_dir()))
        {
            continue;
        }
        if file_type.is_dir() {
            check_nodes(&path, validator, context, call, report)?;
        } else if file_type.is_file() && path.extension().is_some_and(|ext| ext == "acacia") {
            record_file(report, validator.validate_file_issues(&path, None, context));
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
