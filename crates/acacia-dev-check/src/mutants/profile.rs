//! The one engine profile a mutation run scopes the verifier to: every
//! `just plan` and `just check` of the run gets the same `--engine-profile`,
//! so the gate, the baselines and the features of every mutant follow one
//! set of packages.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use acacia_dev_catalog::{
    covering,
    engine_profile::{EngineProfilePlan, derive_profile_from_paths, git_changed_paths, resolve_given_profile},
};
use cargo_metadata::Metadata;

/// What the run's default profile is derived from: the files its scope
/// mutates, as if each of them had changed.
pub(super) enum Scope<'a> {
    /// The paths changed since the merge base with `base`, uncommitted and
    /// untracked files included, as run-steps reads a branch's change.
    Diff { base: &'a str },
    /// Every file of one package, outside the members nested in it.
    Package(&'a str),
    /// These files, relative to the checkout.
    Files(&'a [&'a str]),
    /// Every file: the profile is `full`.
    Everything,
}

/// The run's engine profile, resolved once before the gate plans.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct EngineProfile {
    /// What every `just plan` and `just check` of the run gets as
    /// `--engine-profile`.
    pub(super) selector: String,
    pub(super) label: String,
    /// `given` for an explicit `--engine-profile`, else `derived`.
    pub(super) source: String,
    /// Every enabled package, the required one and `requires` included.
    pub(super) enabled: Vec<String>,
}

impl EngineProfile {
    pub(super) fn from_plan(plan: EngineProfilePlan, given: Option<&str>) -> Self {
        let selector = selector_from_plan(&plan, given);
        Self {
            selector,
            label: plan.label,
            source: plan.source,
            enabled: plan.enabled,
        }
    }

    /// The arguments every plan and check of the run takes.
    pub(super) fn arguments(&self) -> [&str; 2] {
        ["--engine-profile", &self.selector]
    }

    /// `<label> (<source>, <n> packages)`; the source is left out when it is
    /// the label, as run-steps prints it.
    pub(super) fn describe(&self) -> String {
        let count = self.enabled.len();
        let packages = format!("{count} package{}", if count == 1 { "" } else { "s" });
        if self.label == self.source {
            format!("{} ({packages})", self.label)
        } else {
            format!("{} ({}, {packages})", self.label, self.source)
        }
    }

    /// The line a run prints once it has resolved its profile.
    pub(super) fn announce(&self) -> String {
        format!(
            "==> Engine profile {}; every just plan and just check gets --engine-profile {}",
            self.describe(),
            self.selector
        )
    }
}

/// The profile `given` selects, or else the one derived from what `scope`
/// mutates, the same way run-steps derives its default.
pub(super) fn resolve(root: &Path, given: Option<&str>, scope: Scope<'_>) -> Result<EngineProfile, String> {
    let plan = match given {
        Some(selector) => resolve_given_profile(root, selector).map_err(|error| error.to_string())?,
        None => {
            let metadata = acacia_dev_support::workspace_metadata(root).map_err(|error| error.to_string())?;
            let paths = match scope {
                Scope::Diff { base } => git_changed_paths(root, base).map_err(|error| error.to_string())?,
                Scope::Package(package) => package_paths(root, &metadata, package)?,
                Scope::Files(files) => files.iter().map(|file| (*file).to_owned()).collect(),
                Scope::Everything => Vec::new(),
            };
            derive_profile_from_paths(root, &metadata, &paths).map_err(|error| error.to_string())?
        }
    };
    Ok(EngineProfile::from_plan(plan, given))
}

/// The `--engine-profile` argument that selects the same packages as `plan`:
/// the explicit selector when given, else `full`, `core` when no optional
/// package is enabled, or the comma-separated derived optional package ids.
pub(super) fn selector_from_plan(plan: &EngineProfilePlan, given: Option<&str>) -> String {
    if let Some(selector) = given {
        return selector.trim().to_owned();
    }
    if plan.full {
        "full".to_owned()
    } else if plan.requested.is_empty() {
        "core".to_owned()
    } else {
        plan.requested.join(",")
    }
}

/// Every file of `package` that git tracks or does not ignore, relative to
/// `root`, leaving out the files of members nested in its folder.
pub(super) fn package_paths(root: &Path, metadata: &Metadata, package: &str) -> Result<Vec<String>, String> {
    let members = covering::members(root, metadata).map_err(|error| error.to_string())?;
    let folder = members
        .iter()
        .find(|(_, name)| name == package)
        .map(|(folder, _)| folder.clone())
        .ok_or_else(|| format!("package {package} is not a workspace member"))?;
    let folder = if folder.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        folder
    };
    let output = Command::new("git")
        .current_dir(root)
        .args(["ls-files", "-z", "--cached", "--others", "--exclude-standard", "--"])
        .arg(&folder)
        .output()
        .map_err(|error| format!("list the files of {package}: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "list the files of {package}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let listed = String::from_utf8(output.stdout).map_err(|error| format!("read the files of {package}: {error}"))?;
    let mut paths: Vec<String> = listed
        .split('\0')
        .filter(|path| !path.is_empty() && covering::owner(&members, Path::new(path)) == Some(package))
        .map(str::to_owned)
        .collect();
    paths.sort();
    paths.dedup();
    Ok(paths)
}

#[cfg(test)]
#[path = "../tests/mutants/profile.rs"]
mod tests;
