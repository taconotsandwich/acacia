//! `acacia build` and `acacia clean`, and the routes they are the short forms of.

use std::path::{Path, PathBuf};

use acacia_asset::RuntimeRole;
use acacia_build::{
    BuildError, BuildOptions, CleanSelector, EnvOverrides, ManagedHostMode, SizeReportOptions, TargetPlatform,
    build_project_report_outcome, clean_products,
};
use acacia_editor_protocol::{
    build::{BuildProfileId, BuildResultKind, build_profile_parts},
    routes::api,
};
use acacia_project::manifest::ImportCacheRetry;
use serde::{Deserialize, Serialize};

use crate::{
    error::CliError,
    routes::{self, RouteCall, RouteReport},
};

/// The arguments of the build route.
#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct BuildArguments {
    pub profile: Option<String>,
    pub target: Option<String>,
    pub role: Option<RuntimeRole>,
    pub host: Option<String>,
    pub managed_mode: Option<String>,
    pub output_path: Option<PathBuf>,
    pub startup_node_asset: Option<String>,
    pub aot: Option<bool>,
    pub size_report: Option<bool>,
    pub size_reference: Option<u64>,
    pub import_cache_retry: Option<ImportCacheRetry>,
}

/// The arguments of the clean route.
#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct CleanArguments {
    pub id: Option<String>,
    pub role: Option<RuntimeRole>,
    pub target: Option<String>,
    pub profile: Option<String>,
}

#[derive(Deserialize, Serialize)]
struct CleanReport {
    removed: Vec<String>,
}

pub fn cmd_build(project: &Path, arguments: BuildArguments, json: bool) -> Result<(), CliError> {
    routes::run_in_foreground(api::PROJECT_BUILD, Some(project), serde_json::to_value(arguments)?)?.finish(|report| {
        if json {
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Ok(())
    })
}

pub fn cmd_clean(project: &Path, arguments: CleanArguments) -> Result<(), CliError> {
    routes::run_in_foreground(api::PROJECT_CLEAN, Some(project), serde_json::to_value(arguments)?)?.finish(|value| {
        let report: CleanReport = serde_json::from_value(value)?;
        for path in report.removed {
            println!("removed {path}");
        }
        Ok(())
    })
}

/// The build route.
pub(crate) fn run_build(call: &RouteCall) -> Result<RouteReport, CliError> {
    let project = call.required_project()?;
    let arguments: BuildArguments = serde_json::from_value(call.arguments.clone())?;
    let profile = arguments.profile.as_deref().unwrap_or("dev").parse()?;
    let role = arguments.role.unwrap_or_default();
    let target = match arguments.target {
        Some(target) => target.parse()?,
        None if role.is_server() => default_native_target()?,
        None => TargetPlatform::detect_host(),
    };
    let managed_mode = arguments
        .managed_mode
        .map(|mode| mode.parse::<ManagedHostMode>())
        .transpose()?;
    let size_report = arguments.size_report.unwrap_or_default() || arguments.size_reference.is_some();
    let options = BuildOptions {
        size_report: size_report.then_some(SizeReportOptions {
            reference_bytes: arguments.size_reference,
        }),
        managed_mode,
        bundle_dir: arguments.output_path,
        startup_node_asset: arguments.startup_node_asset,
        aot: arguments.aot,
        host: arguments.host,
        import_cache_retry: arguments.import_cache_retry,
        overrides: EnvOverrides::read(|name| std::env::var_os(name)),
        cancellation: Some(call.cancellation.clone()),
        ..Default::default()
    };
    let (report, outcome) = build_project_report_outcome(project, profile, target, role, options);
    let failure = outcome.err().map(CliError::from);
    match failure {
        Some(cancelled) if report.result == BuildResultKind::Cancelled => Err(cancelled),
        failure => Ok(RouteReport {
            value: serde_json::to_value(&report)?,
            failure,
        }),
    }
}

/// The clean route. Once it removes something it runs to its end.
pub(crate) fn run_clean(call: &RouteCall) -> Result<RouteReport, CliError> {
    let project = call.required_project()?;
    let selector = clean_selector(serde_json::from_value(call.arguments.clone())?)?;
    if call.is_cancelled() {
        return Err(CliError::Cancelled);
    }
    let removed = clean_products(project, &selector).map_err(BuildError::from)?;
    let report = CleanReport {
        removed: removed.iter().map(|path| path.display().to_string()).collect(),
    };
    Ok(RouteReport {
        value: serde_json::to_value(report)?,
        failure: None,
    })
}

fn clean_selector(arguments: CleanArguments) -> Result<CleanSelector, CliError> {
    match arguments {
        CleanArguments {
            id: Some(id),
            role: None,
            target: None,
            profile: None,
        } => {
            let id = BuildProfileId(id);
            let (target, configuration, role) = build_profile_parts(&id).ok_or(CliError::CleanProfileId)?;
            Ok(CleanSelector {
                role: Some(role),
                target: Some(target.parse()?),
                profile: Some(configuration.profile().parse()?),
            })
        }
        CleanArguments {
            id: None,
            role,
            target,
            profile,
        } => Ok(CleanSelector {
            role,
            target: target.map(|target| target.parse()).transpose()?,
            profile: profile.map(|profile| profile.parse()).transpose()?,
        }),
        _ => Err(CliError::CleanSelection),
    }
}

/// The target a command builds for when it is to run on this machine.
pub(crate) fn default_native_target() -> Result<TargetPlatform, CliError> {
    if let Some(target) = TargetPlatform::detect_native_host() {
        return Ok(target);
    }

    let os_target = TargetPlatform::detect_host();
    Err(CliError::UnsupportedHostArchitecture {
        target: os_target,
        expected_arch: os_target
            .fixed_architecture()
            .expect("detected host platforms have a fixed architecture"),
        host_arch: std::env::consts::ARCH,
    })
}

#[cfg(test)]
#[path = "tests/build/mod.rs"]
mod tests;
