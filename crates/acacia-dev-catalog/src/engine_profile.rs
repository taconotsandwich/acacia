//! Engine-profile resolution, derivation from changed paths, and scoped host
//! command rewriting for the verifier catalog.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    process::Command,
};

use acacia_dev_support::process::{VERIFIER_HELPER_TIMEOUT, run_captured_command};
use acacia_engine_packages::{
    CargoFeatureContext, EDITOR_CORE_PACKAGE, REQUIRED_ENGINE_PACKAGE, ResolvedEnginePackages,
    cargo_features_for_package, catalog, editor_build_profile_root, managed_engine_package_defines,
    managed_sources::ManagedSourceCatalog, package_spec, resolve_bundled_editor_build_profile,
    resolve_editor_build_plan, resolve_editor_engine_packages,
};
use cargo_metadata::Metadata;
use serde::Serialize;

use crate::covering;

#[path = "engine_profile/managed.rs"]
mod managed;
#[path = "engine_profile/rewrite.rs"]
mod rewrite;

pub use rewrite::{RewriteOutcome, apply_to_steps, rewrite_row_command, rewrite_step, split_lint_command};

/// Environment variable exported by `run-steps` carrying the enabled engine
/// package ids (comma-separated) for the current verifier run.
pub const ACACIA_ENGINE_PROFILE: &str = "ACACIA_ENGINE_PROFILE";

/// Left-out reason for a `profile=full` step under a narrower profile.
pub const FULL_ONLY_REASON: &str = "full only";

/// Left-out reason for a step whose packages or targets lie outside the
/// active engine profile.
pub const OUTSIDE_PROFILE_REASON: &str = "outside profile";

/// Resolved engine profile payload printed by `acacia-dev-catalog engine-profile`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct EngineProfilePlan {
    /// `"given"` for an explicit `--engine-profile` selector, or `"derived"`.
    pub source: String,
    /// Human-readable profile name (`"2d"`, `"full"`, `"custom"`, `"derived"`, ...).
    pub label: String,
    /// Whether every catalog package is enabled.
    pub full: bool,
    /// Optional root packages requested directly or derived before `requires` expansion.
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
pub fn parse_enabled_profile(raw: &str) -> Result<ResolvedEnginePackages, String> {
    let mut seen = BTreeSet::new();
    let mut optional = Vec::new();
    for part in raw.split(',') {
        let id = part.trim();
        if id.is_empty() {
            return Err(format!("{ACACIA_ENGINE_PROFILE} contains an empty package id"));
        }
        if package_spec(id).is_none() {
            return Err(format!("{ACACIA_ENGINE_PROFILE}: unknown engine package `{id}`"));
        }
        if !seen.insert(id) {
            return Err(format!("{ACACIA_ENGINE_PROFILE}: duplicate engine package `{id}`"));
        }
        if id != REQUIRED_ENGINE_PACKAGE {
            optional.push(id);
        }
    }
    if seen.is_empty() {
        return Err(format!("{ACACIA_ENGINE_PROFILE} must list at least one package"));
    }
    resolve_editor_engine_packages(optional).map_err(|error| format!("{ACACIA_ENGINE_PROFILE}: {error}"))
}

/// Reads [`ACACIA_ENGINE_PROFILE`] from the process environment, returning
/// `None` when unset or blank.
pub fn active_profile() -> Result<Option<ResolvedEnginePackages>, String> {
    match std::env::var(ACACIA_ENGINE_PROFILE) {
        Ok(value) if value.trim().is_empty() => Ok(None),
        Ok(value) => parse_enabled_profile(&value).map(Some),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(error) => Err(format!("read {ACACIA_ENGINE_PROFILE}: {error}")),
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

/// Builds an [`EngineProfilePlan`] from an explicit `--engine-profile` selector.
pub fn resolve_given_profile(root: &Path, selector: &str) -> Result<EngineProfilePlan, String> {
    let plan = resolve_editor_build_plan(&editor_build_profile_root(root), selector).map_err(|error| error.to_string())?;
    let label = if plan.source == "profile" {
        plan.mode
    } else {
        "custom".to_owned()
    };
    Ok(build_plan(root, "given", label, &plan.packages))
}

/// Derives an [`EngineProfilePlan`] from `paths` relative to `root`. An empty
/// slice produces `full`.
pub fn derive_profile_from_paths(
    root: &Path,
    metadata: &Metadata,
    paths: &[String],
) -> Result<EngineProfilePlan, String> {
    if paths.is_empty() {
        let full = resolve_bundled_editor_build_profile("full").map_err(|error| error.to_string())?;
        return Ok(build_plan(root, "derived", "full".to_owned(), &full.packages));
    }
    let members = covering::members(root, metadata)?;
    let rev_deps = non_optional_dependents(metadata);
    let mut reached = BTreeSet::new();
    let mut pending = Vec::new();
    for path in paths {
        if let Some(member) = covering::owner(&members, Path::new(path))
            && reached.insert(member.to_owned())
        {
            pending.push(member.to_owned());
        }
    }
    while let Some(member) = pending.pop() {
        if let Some(dependents) = rev_deps.get(&member) {
            for dependent in dependents {
                if reached.insert(dependent.clone()) {
                    pending.push(dependent.clone());
                }
            }
        }
    }
    let mut roots = BTreeSet::new();
    for spec in catalog() {
        if spec.crates.iter().any(|krate| reached.contains(*krate)) {
            roots.insert(spec.id);
        }
        if spec.editor_crates.iter().any(|krate| reached.contains(*krate)) {
            roots.insert(EDITOR_CORE_PACKAGE);
        }
    }
    match managed_reach(root, &members, paths)? {
        managed::Reach::Packages(packages) => roots.extend(packages),
        managed::Reach::Full => {
            let full = resolve_bundled_editor_build_profile("full").map_err(|error| error.to_string())?;
            return Ok(build_plan(root, "derived", "full".to_owned(), &full.packages));
        }
    }
    for path in paths {
        let full_path = root.join(path);
        if full_path.is_file()
            && let Ok(text) = std::fs::read_to_string(&full_path)
        {
            roots.extend(feature_gate_packages(&text));
            if path.ends_with(".cs") {
                roots.extend(managed::define_packages(&text));
            }
        }
    }
    let optional = roots
        .into_iter()
        .filter(|id| *id != REQUIRED_ENGINE_PACKAGE)
        .collect::<Vec<_>>();
    let resolved = resolve_editor_engine_packages(optional).map_err(|error| error.to_string())?;
    let label = if is_full_profile(&resolved) {
        "full".to_owned()
    } else if resolved.requested().is_empty() {
        "core".to_owned()
    } else {
        "derived".to_owned()
    };
    Ok(build_plan(root, "derived", label, &resolved))
}

/// What the C# files among `paths` reach together: the paths a C# project
/// outside the workspace holds.
fn managed_reach(root: &Path, members: &[(PathBuf, String)], paths: &[String]) -> Result<managed::Reach, String> {
    let mut packages = BTreeSet::new();
    let outside = paths
        .iter()
        .filter(|path| covering::owner(members, Path::new(path)).is_none())
        .collect::<Vec<_>>();
    if outside.is_empty() {
        return Ok(managed::Reach::Packages(packages));
    }
    let projects = covering::managed::projects(root, members)?;
    let sources = ManagedSourceCatalog::load(root).map_err(|error| error.to_string())?;
    for path in outside {
        if covering::managed::holders(&projects, path).is_empty() {
            continue;
        }
        match managed::reach(&sources, Path::new(path)) {
            managed::Reach::Packages(reached) => packages.extend(reached),
            managed::Reach::Full => return Ok(managed::Reach::Full),
        }
    }
    Ok(managed::Reach::Packages(packages))
}

/// Non-optional workspace reverse dependencies (normal, build and dev).
/// Optional dependencies are excluded so composition roots such as
/// `acacia-editor-manifest` and `acacia-runtime` do not fan a single-package
/// edit out across unrelated packages.
pub fn non_optional_dependents(metadata: &Metadata) -> BTreeMap<String, BTreeSet<String>> {
    let names = metadata
        .workspace_packages()
        .into_iter()
        .map(|package| package.name.as_str())
        .collect::<BTreeSet<_>>();
    let mut dependents = BTreeMap::<String, BTreeSet<String>>::new();
    for package in metadata.workspace_packages() {
        for dependency in &package.dependencies {
            if dependency.optional
                || dependency.path.is_none()
                || dependency.name == package.name.as_str()
                || !names.contains(dependency.name.as_str())
            {
                continue;
            }
            dependents
                .entry(dependency.name.clone())
                .or_default()
                .insert(package.name.to_string());
        }
    }
    dependents
}

/// Engine package ids named by `feature = "<id>"` or
/// `feature = "editor-package-<id>"` gates in `text`.
pub fn feature_gate_packages(text: &str) -> BTreeSet<&'static str> {
    let mut packages = BTreeSet::new();
    let bytes = text.as_bytes();
    let mut cursor = 0;
    while let Some(offset) = text[cursor..].find("feature") {
        let start = cursor + offset;
        let end = start + "feature".len();
        cursor = end;
        if start > 0 && is_ident_byte(bytes[start - 1]) {
            continue;
        }
        if end < bytes.len() && is_ident_byte(bytes[end]) {
            continue;
        }
        let mut at = skip_ascii_whitespace(bytes, end);
        if bytes.get(at) != Some(&b'=') {
            continue;
        }
        at = skip_ascii_whitespace(bytes, at + 1);
        if bytes.get(at) != Some(&b'"') {
            continue;
        }
        let value_start = at + 1;
        let Some(value_len) = bytes[value_start..]
            .iter()
            .position(|byte| *byte == b'"' || *byte == b'\n' || *byte == b'\r')
        else {
            continue;
        };
        if bytes[value_start + value_len] != b'"' {
            continue;
        }
        let value = &text[value_start..value_start + value_len];
        let candidate = value.strip_prefix("editor-package-").unwrap_or(value);
        if let Some(spec) = package_spec(candidate) {
            packages.insert(spec.id);
        }
        cursor = value_start + value_len + 1;
    }
    packages
}

fn is_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn skip_ascii_whitespace(bytes: &[u8], mut at: usize) -> usize {
    while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
        at += 1;
    }
    at
}

/// Changed paths relative to `root` against `base` (merge base with `base`,
/// plus uncommitted edits and untracked files), matching `covering.sh`.
pub fn git_changed_paths(root: &Path, base: &str) -> Result<Vec<String>, String> {
    let base_ref = resolve_git_base(root, base)?;
    let mut paths = BTreeSet::new();
    for args in [
        vec!["diff", "-z", "--name-only", &base_ref],
        vec!["diff", "-z", "--name-only", "HEAD"],
        vec!["ls-files", "-z", "--others", "--exclude-standard"],
    ] {
        let output = run_git(root, &args)?;
        for entry in output.split(|byte| *byte == 0) {
            if entry.is_empty() {
                continue;
            }
            let path = std::str::from_utf8(entry)
                .map_err(|error| format!("git changed path is not UTF-8: {error}"))?
                .to_owned();
            paths.insert(path);
        }
    }
    Ok(paths.into_iter().collect())
}

fn resolve_git_base(root: &Path, base: &str) -> Result<String, String> {
    if git_ref_exists(root, base) {
        return Ok(format!("{base}...HEAD"));
    }
    if base == "main" && git_ref_exists(root, "origin/main") {
        return Ok("origin/main...HEAD".to_owned());
    }
    Err(format!("git ref `{base}` was not found in {}", root.display()))
}

fn git_ref_exists(root: &Path, reference: &str) -> bool {
    let mut command = Command::new("git");
    command
        .current_dir(root)
        .args(["rev-parse", "--verify", "--quiet", reference]);
    run_captured_command(&mut command, VERIFIER_HELPER_TIMEOUT).is_ok_and(|output| output.status.success())
}

fn run_git(root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut command = Command::new("git");
    command.current_dir(root).args(args);
    let output = run_captured_command(&mut command, VERIFIER_HELPER_TIMEOUT)
        .map_err(|error| format!("git {}: {error}", args.join(" ")))?;
    if !output.status.success() {
        return Err(format!(
            "git {} failed with {}: {}",
            args.join(" "),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(output.stdout)
}

fn build_plan(root: &Path, source: &str, label: String, packages: &ResolvedEnginePackages) -> EngineProfilePlan {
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

/// `acacia-dev-catalog engine-profile <selector> <covering-json>`: resolves an
/// explicit selector or derives the profile from `<covering-json>` (or git
/// changes against `main` when empty) and prints the JSON plan.
pub fn print_engine_profile(selector: &str, covering_json: &str) -> Result<(), String> {
    let root = acacia_dev_support::workspace_root().map_err(|error| error.to_string())?;
    let selector = selector.trim();
    let plan = if !selector.is_empty() {
        resolve_given_profile(&root, selector)?
    } else {
        let covering_paths = serde_json::from_str::<Vec<String>>(covering_json)
            .map_err(|error| format!("engine-profile covering paths must be a JSON array: {error}"))?;
        let paths = if !covering_paths.is_empty() {
            covering_paths
        } else {
            git_changed_paths(&root, "main")?
        };
        let metadata = acacia_dev_support::workspace_metadata(&root).map_err(|error| error.to_string())?;
        derive_profile_from_paths(&root, &metadata, &paths)?
    };
    let json = serde_json::to_string(&plan).map_err(|error| format!("serialize engine profile: {error}"))?;
    println!("{json}");
    Ok(())
}

#[cfg(test)]
#[path = "tests/engine_profile/mod.rs"]
mod tests;
