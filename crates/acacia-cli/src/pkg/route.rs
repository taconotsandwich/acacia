//! The `acacia pkg` commands, and the Packages routes they are the short forms of.

use std::path::{Path, PathBuf};

use acacia_editor_protocol::routes::api;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{PackageEntry, add, install, list, new_package, override_path::override_path, publish, remove, update};
use crate::{
    error::CliError,
    routes::{self, RouteCall, RouteReport, path_for_worker},
};

/// The arguments of the add route.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct AddArguments {
    name_or_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<bool>,
}

/// The arguments of the remove route.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RemoveArguments {
    name: String,
}

/// The arguments of the update route.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct UpdateArguments {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
}

/// The arguments of the override path route.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct OverridePathArguments {
    #[serde(skip_serializing_if = "Option::is_none")]
    create: Option<bool>,
}

/// The arguments of the new route.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct NewArguments {
    name: String,
}

/// The arguments of the publish route.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PublishArguments {
    #[serde(skip_serializing_if = "Option::is_none")]
    package: Option<PathBuf>,
    version: String,
}

#[derive(Deserialize, Serialize)]
struct Installed {
    packages: Vec<PackageEntry>,
}

#[derive(Deserialize, Serialize)]
struct Added {
    added: String,
    packages: Vec<PackageEntry>,
}

#[derive(Deserialize, Serialize)]
struct Removed {
    removed: String,
}

#[derive(Deserialize, Serialize)]
struct Updated {
    updated: Option<String>,
    packages: Vec<PackageEntry>,
}

#[derive(Deserialize, Serialize)]
struct Listed {
    locked: bool,
    packages: Vec<PackageEntry>,
}

#[derive(Deserialize, Serialize)]
struct OverridePath {
    path: PathBuf,
}

#[derive(Deserialize, Serialize)]
struct Published {
    name: String,
    version: String,
    pushed: bool,
}

pub fn cmd_pkg_install(project: &Path) -> Result<(), CliError> {
    routes::run_in_foreground(api::PROJECT_PACKAGES_INSTALL, Some(project), json!({}))?.finish(|_| Ok(()))
}

pub fn cmd_pkg_add(
    project: &Path,
    name_or_url: &str,
    tag: Option<&str>,
    branch: Option<&str>,
    path: bool,
) -> Result<(), CliError> {
    let arguments = AddArguments {
        name_or_url: name_or_url.to_owned(),
        tag: tag.map(str::to_owned),
        branch: branch.map(str::to_owned),
        path: Some(path),
    };
    let mut for_editor = arguments.clone();
    if path {
        let package = path_for_worker(project, Path::new(name_or_url))?;
        for_editor.name_or_url = package.to_string_lossy().into_owned();
    }
    routes::run_in_foreground_with(
        api::PROJECT_PACKAGES_ADD,
        Some(project),
        serde_json::to_value(arguments)?,
        serde_json::to_value(for_editor)?,
    )?
    .finish(|_| Ok(()))
}

pub fn cmd_pkg_remove(project: &Path, name: &str) -> Result<(), CliError> {
    let arguments = serde_json::to_value(RemoveArguments { name: name.to_owned() })?;
    routes::run_in_foreground(api::PROJECT_PACKAGES_REMOVE, Some(project), arguments)?.finish(|_| Ok(()))
}

pub fn cmd_pkg_update(project: &Path, name: Option<&str>) -> Result<(), CliError> {
    let arguments = serde_json::to_value(UpdateArguments {
        name: name.map(str::to_owned),
    })?;
    routes::run_in_foreground(api::PROJECT_PACKAGES_UPDATE, Some(project), arguments)?.finish(|_| Ok(()))
}

pub fn cmd_pkg_list(project: &Path) -> Result<(), CliError> {
    routes::run_in_foreground(api::PROJECT_PACKAGES_LIST, Some(project), json!({}))?.finish(|value| {
        let listed: Listed = serde_json::from_value(value)?;
        if !listed.locked {
            eprintln!("no packages.lock found");
        }
        for entry in listed.packages {
            let commit_short = &entry.commit[..7.min(entry.commit.len())];
            let local_marker = if entry.local_override { " (local override)" } else { "" };
            println!(
                "{:<20} {:<10} {} ({}){}",
                entry.name, entry.version, entry.source, commit_short, local_marker
            );
        }
        Ok(())
    })
}

pub fn cmd_pkg_override_path(project: &Path, create: bool) -> Result<(), CliError> {
    let arguments = serde_json::to_value(OverridePathArguments { create: Some(create) })?;
    routes::run_in_foreground(api::PROJECT_PACKAGES_OVERRIDE_PATH, Some(project), arguments)?.finish(|value| {
        let report: OverridePath = serde_json::from_value(value)?;
        println!("{}", report.path.display());
        Ok(())
    })
}

pub fn cmd_pkg_new(name: &str) -> Result<(), CliError> {
    let arguments = serde_json::to_value(NewArguments { name: name.to_owned() })?;
    routes::run_in_foreground(api::PROJECT_PACKAGES_NEW, None, arguments)?.finish(|_| Ok(()))
}

pub fn cmd_pkg_publish(package: &Path, version: &str) -> Result<(), CliError> {
    let arguments = serde_json::to_value(PublishArguments {
        package: Some(package.to_owned()),
        version: version.to_owned(),
    })?;
    routes::run_in_foreground(api::PROJECT_PACKAGES_PUBLISH, None, arguments)?.finish(|_| Ok(()))
}

/// The install route.
pub(crate) fn run_install(call: &RouteCall) -> Result<RouteReport, CliError> {
    call.ensure_running()?;
    let packages = install(call, call.required_project()?)?;
    report(&Installed { packages })
}

/// The add route.
pub(crate) fn run_add(call: &RouteCall) -> Result<RouteReport, CliError> {
    call.ensure_running()?;
    let arguments: AddArguments = serde_json::from_value(call.arguments.clone())?;
    let (added, packages) = add(
        call,
        call.required_project()?,
        &arguments.name_or_url,
        arguments.tag.as_deref(),
        arguments.branch.as_deref(),
        arguments.path.unwrap_or_default(),
    )?;
    report(&Added { added, packages })
}

/// The remove route.
pub(crate) fn run_remove(call: &RouteCall) -> Result<RouteReport, CliError> {
    call.ensure_running()?;
    let arguments: RemoveArguments = serde_json::from_value(call.arguments.clone())?;
    remove(call.required_project()?, &arguments.name)?;
    report(&Removed {
        removed: arguments.name,
    })
}

/// The update route.
pub(crate) fn run_update(call: &RouteCall) -> Result<RouteReport, CliError> {
    call.ensure_running()?;
    let arguments: UpdateArguments = serde_json::from_value(call.arguments.clone())?;
    let packages = update(call, call.required_project()?, arguments.name.as_deref())?;
    report(&Updated {
        updated: arguments.name,
        packages,
    })
}

/// The list route.
pub(crate) fn run_list(call: &RouteCall) -> Result<RouteReport, CliError> {
    call.ensure_running()?;
    let packages = list(call.required_project()?)?;
    report(&Listed {
        locked: packages.is_some(),
        packages: packages.unwrap_or_default(),
    })
}

/// The override path route.
pub(crate) fn run_override_path(call: &RouteCall) -> Result<RouteReport, CliError> {
    call.ensure_running()?;
    let arguments: OverridePathArguments = serde_json::from_value(call.arguments.clone())?;
    let path = override_path(call.required_project()?, arguments.create.unwrap_or_default())?;
    report(&OverridePath { path })
}

/// The new route.
pub(crate) fn run_new(call: &RouteCall) -> Result<RouteReport, CliError> {
    call.ensure_running()?;
    let arguments: NewArguments = serde_json::from_value(call.arguments.clone())?;
    new_package(&arguments.name)?;
    Ok(RouteReport {
        value: Value::Null,
        failure: None,
    })
}

/// The publish route.
pub(crate) fn run_publish(call: &RouteCall) -> Result<RouteReport, CliError> {
    call.ensure_running()?;
    let arguments: PublishArguments = serde_json::from_value(call.arguments.clone())?;
    let package = arguments.package.unwrap_or_else(|| PathBuf::from("."));
    let (name, pushed) = publish(&package, &arguments.version)?;
    report(&Published {
        name,
        version: arguments.version,
        pushed,
    })
}

fn report(value: &impl Serialize) -> Result<RouteReport, CliError> {
    Ok(RouteReport {
        value: serde_json::to_value(value)?,
        failure: None,
    })
}
