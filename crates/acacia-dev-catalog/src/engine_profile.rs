//! Engine-profile resolution and scoped host command rewriting for the
//! verifier catalog.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use acacia_dev_support::DEFAULT_ENGINE_PROFILE;
use acacia_engine_packages::{
    CargoFeatureContext, EDITOR_CORE_PACKAGE, REQUIRED_ENGINE_PACKAGE, ResolvedEnginePackages,
    cargo_features_for_package, catalog, editor_build_profile_root, managed_engine_package_defines, package_spec,
    resolve_bundled_editor_build_profile, resolve_editor_build_plan, resolve_editor_engine_packages,
};
use serde::Serialize;

#[path = "engine_profile/dotnet_tests.rs"]
mod dotnet_tests;
#[path = "engine_profile/error.rs"]
mod error;
#[path = "engine_profile/rewrite.rs"]
mod rewrite;

pub use error::EngineProfileError;
pub use rewrite::{RewriteOutcome, apply_to_steps, rewrite_row_command, rewrite_step, split_lint_command};

/// Environment variable exported by `run-steps` carrying the enabled engine
/// package ids (comma-separated) for the current verifier run.
pub const ACACIA_ENGINE_PROFILE: &str = "ACACIA_ENGINE_PROFILE";

/// Left-out reason for a `profile=full` step under a narrower profile.
pub const FULL_ONLY_REASON: &str = "full only";

/// Left-out reason for a step whose packages or targets lie outside the
/// active engine profile. A step whose Play child lacks packages also names
/// them.
pub const OUTSIDE_PROFILE_REASON: &str = "outside profile";

/// Resolved engine profile payload printed by `acacia-dev-catalog engine-profile`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct EngineProfilePlan {
    /// `"given"` for an explicit `--engine-profile` selector, or `"default"`
    /// for [`DEFAULT_ENGINE_PROFILE`] when none is given.
    pub source: String,
    /// The selector that resolves this plan again: the given one, trimmed,
    /// or [`DEFAULT_ENGINE_PROFILE`].
    pub selector: String,
    /// Human-readable profile name (`"core"`, `"2d"`, `"full"`, `"custom"`, ...).
    pub label: String,
    /// Whether every catalog package is enabled.
    pub full: bool,
    /// Optional root packages the selector requests, before `requires` expansion.
    pub requested: Vec<String>,
    /// All enabled engine package ids (including required packages and `requires` closure).
    pub enabled: Vec<String>,
    /// Comma-separated enabled ids for `ACACIA_ENGINE_PROFILE`.
    pub enabled_csv: String,
    /// Semicolon-separated `AcaciaEnginePackageDefines` for dotnet builds; empty at `full`.
    pub managed_defines: String,
    /// Per-profile absolute `AcaciaDotnetOutputRoot` under `target/dotnet/filtered/`; empty at `full`.
    pub dotnet_output_root: String,
}

/// Maps a verifier-scoped host crate to its engine-package feature context.
pub fn scoped_host_context(package: &str) -> Option<CargoFeatureContext> {
    match package {
        "acacia-editor-app" => Some(CargoFeatureContext::EditorApp),
        "acacia-editor-cli" => Some(CargoFeatureContext::EditorCli),
        "acacia-editor-manifest" => Some(CargoFeatureContext::EditorManifest),
        "acacia-editor-shaders" => Some(CargoFeatureContext::EditorShaders),
        "acacia-play-child" => Some(CargoFeatureContext::PlayChild),
        "acacia-cli" => Some(CargoFeatureContext::Cli),
        "acacia-build" => Some(CargoFeatureContext::Build),
        "acacia-run" => Some(CargoFeatureContext::Run),
        "acacia-import" => Some(CargoFeatureContext::Import),
        "acacia-import-cli" => Some(CargoFeatureContext::ImportCli),
        "acacia-test-runner" => Some(CargoFeatureContext::TestRunner),
        _ => None,
    }
}

/// Whether `packages` enables every engine package in the catalog.
pub fn is_full_profile(packages: &ResolvedEnginePackages) -> bool {
    catalog().iter().all(|spec| packages.contains(spec.id))
}

/// Parses a comma-separated list of enabled engine package ids (as carried in
/// [`ACACIA_ENGINE_PROFILE`]) into a [`ResolvedEnginePackages`].
pub fn parse_enabled_profile(raw: &str) -> Result<ResolvedEnginePackages, EngineProfileError> {
    let mut seen = BTreeSet::new();
    let mut optional = Vec::new();
    for part in raw.split(',') {
        let id = part.trim();
        if id.is_empty() {
            return Err(EngineProfileError::EmptyPackageId);
        }
        if package_spec(id).is_none() {
            return Err(EngineProfileError::UnknownPackage { id: id.to_owned() });
        }
        if !seen.insert(id) {
            return Err(EngineProfileError::DuplicatePackage { id: id.to_owned() });
        }
        if id != REQUIRED_ENGINE_PACKAGE {
            optional.push(id);
        }
    }
    if seen.is_empty() {
        return Err(EngineProfileError::EmptyProfile);
    }
    resolve_editor_engine_packages(optional).map_err(EngineProfileError::ResolveEnvPackages)
}

/// Reads [`ACACIA_ENGINE_PROFILE`] from the process environment, returning
/// `None` when unset or blank.
pub fn active_profile() -> Result<Option<ResolvedEnginePackages>, EngineProfileError> {
    match std::env::var(ACACIA_ENGINE_PROFILE) {
        Ok(value) if value.trim().is_empty() => Ok(None),
        Ok(value) => parse_enabled_profile(&value).map(Some),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(error) => Err(EngineProfileError::ReadEnv(error)),
    }
}

/// Engine packages enabled by `enabled_local_features` on a scoped host crate.
pub fn packages_enabled_on_host(
    context: CargoFeatureContext,
    enabled_local_features: &BTreeSet<String>,
) -> BTreeSet<&'static str> {
    let mut packages = BTreeSet::new();
    for spec in catalog() {
        let features = cargo_features_for_package(context, spec.id);
        if !features.is_empty() && features.iter().all(|feature| enabled_local_features.contains(*feature)) {
            packages.insert(spec.id);
        }
    }
    if context == CargoFeatureContext::Cli {
        if enabled_local_features.contains("editor") {
            packages.insert(EDITOR_CORE_PACKAGE);
        }
        if enabled_local_features.contains("lighting") {
            packages.insert("acacia-rendering3d");
        }
    }
    packages
}

/// Builds the [`EngineProfilePlan`] of an explicit `--engine-profile`
/// selector, or of the bundled [`DEFAULT_ENGINE_PROFILE`] when none is given.
/// Every verifier entry point resolves its profile here, so the default is
/// applied in one place and a wider profile runs only when a selector names
/// it.
pub fn resolve_profile(root: &Path, selector: Option<&str>) -> Result<EngineProfilePlan, EngineProfileError> {
    let Some(selector) = selector else {
        let default = resolve_bundled_editor_build_profile(DEFAULT_ENGINE_PROFILE)?;
        return Ok(build_plan(
            root,
            "default",
            DEFAULT_ENGINE_PROFILE,
            default.profile.id,
            &default.packages,
        ));
    };
    let selector = selector.trim();
    let plan = resolve_editor_build_plan(&editor_build_profile_root(root), selector)?;
    let label = if plan.source == "profile" {
        plan.mode
    } else {
        "custom".to_owned()
    };
    Ok(build_plan(root, "given", selector, label, &plan.packages))
}

fn build_plan(
    root: &Path,
    source: &str,
    selector: &str,
    label: String,
    packages: &ResolvedEnginePackages,
) -> EngineProfilePlan {
    let full = is_full_profile(packages);
    let enabled = packages.enabled().to_vec();
    let enabled_csv = enabled.join(",");
    let (managed_defines, dotnet_output_root) = if full {
        (String::new(), String::new())
    } else {
        (
            managed_engine_package_defines(packages),
            dotnet_output_root_for(root, &enabled_csv).display().to_string(),
        )
    };
    EngineProfilePlan {
        source: source.to_owned(),
        selector: selector.to_owned(),
        label,
        full,
        requested: packages.requested().to_vec(),
        enabled,
        enabled_csv,
        managed_defines,
        dotnet_output_root,
    }
}

/// Deterministic per-profile dotnet output folder under `target/dotnet/filtered/`.
pub fn dotnet_output_root_for(root: &Path, enabled_csv: &str) -> PathBuf {
    let hash = fnv1a_64(enabled_csv.as_bytes());
    root.join("target/dotnet/filtered").join(format!("profile-{hash:016x}"))
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// `acacia-dev-catalog engine-profile <selector>`: prints the JSON plan of
/// `selector`, or of the default when it is empty.
pub fn print_engine_profile(selector: &str) -> Result<(), EngineProfileError> {
    let root = acacia_dev_support::workspace_root()?;
    let plan = resolve_profile(&root, Some(selector).filter(|selector| !selector.is_empty()))?;
    let json = serde_json::to_string(&plan).map_err(EngineProfileError::SerializePlan)?;
    println!("{json}");
    Ok(())
}

#[cfg(test)]
#[path = "tests/engine_profile/mod.rs"]
mod tests;
