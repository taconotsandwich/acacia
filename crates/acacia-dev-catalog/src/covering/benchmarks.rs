//! The benchmark targets that measure a change, reusing the workspace member
//! and C# project ownership rules of [`crate::covering`].

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    process::Command,
};

use acacia_bench::registry::{BenchmarkRegistry, BenchmarkTarget, Metric, Runner};
use acacia_dev_support::DEFAULT_ENGINE_PROFILE;
use acacia_engine_packages::{
    EnginePackageKind, ResolvedEnginePackages, cargo_feature_context_for_crate, cargo_features_for_package, catalog,
    generated_default_cargo_features_for_context, resolve_bundled_editor_build_profile, resolve_engine_packages,
    scoped_cargo_features,
};
use cargo_metadata::Package;

use super::{PathOwners, Use, classify_paths, dependents, managed, members};

#[derive(Debug, thiserror::Error)]
pub enum BenchmarkCoveringError {
    #[error("{0}")]
    Usage(String),
    #[error("{0}")]
    Covering(#[from] super::CoveringError),
    #[error("{0}")]
    Registry(#[from] acacia_bench::registry::RegistryError),
    #[error("list changed paths since `{base}`: {message}")]
    GitChangedPaths { base: String, message: String },
    #[error("resolve default engine profile: {0}")]
    DefaultProfile(String),
    #[error("resolve required engine packages for `{target}`: {message}")]
    EngineProfile { target: String, message: String },
}

/// One benchmark target covering a change, with its ready command.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CoveredBenchmark {
    pub id: String,
    pub counted: bool,
    pub direct: bool,
    pub runner: Runner,
    pub metric: Metric,
    pub case_count: usize,
    pub capabilities: Vec<String>,
    pub engine_profile: Option<String>,
}

impl CoveredBenchmark {
    pub fn command(&self) -> String {
        match &self.engine_profile {
            Some(profile) => format!("just bench run {} --engine-profile {profile}", self.id),
            None => format!("just bench run {}", self.id),
        }
    }

    pub fn kind_label(&self) -> String {
        if self.counted {
            "counted".to_owned()
        } else {
            self.metric.to_string()
        }
    }
}

/// Benchmarks covering a set of changed paths, plus what has no benchmark.
#[derive(Debug, Default, Eq, PartialEq)]
pub struct BenchmarkCovering {
    /// Targets covering the change: counted first, direct crate targets before
    /// dependent targets, then by target id.
    pub targets: Vec<CoveredBenchmark>,
    /// Paths no workspace member, C# project or command target source holds.
    pub unowned: Vec<String>,
    /// Changed workspace members that no benchmark target reaches.
    pub uncovered_members: Vec<String>,
    /// Changed C# projects that no benchmark target reaches.
    pub uncovered_projects: Vec<String>,
}

#[derive(Debug, Eq, PartialEq)]
pub enum CoveringArgs {
    Help,
    Git { base: String },
    Paths(Vec<String>),
}

pub fn parse_args(args: &[String]) -> Result<CoveringArgs, BenchmarkCoveringError> {
    let mut base: Option<String> = None;
    let mut paths: Vec<String> = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg == "-h" || arg == "--help" {
            return Ok(CoveringArgs::Help);
        }
        if arg == "--path" {
            let Some(value) = args.get(index + 1) else {
                return Err(BenchmarkCoveringError::Usage("--path requires a path value".to_owned()));
            };
            push_path(&mut paths, value)?;
            index += 2;
            continue;
        }
        if let Some(value) = arg.strip_prefix("--path=") {
            push_path(&mut paths, value)?;
            index += 1;
            continue;
        }
        if arg.starts_with('-') {
            return Err(BenchmarkCoveringError::Usage(format!(
                "unknown bench covering option `{arg}`"
            )));
        }
        if base.is_some() {
            return Err(BenchmarkCoveringError::Usage(format!(
                "unexpected extra base argument `{arg}`"
            )));
        }
        let trimmed = arg.trim();
        if trimmed.is_empty() {
            return Err(BenchmarkCoveringError::Usage(
                "base revision must be nonempty".to_owned(),
            ));
        }
        base = Some(trimmed.to_owned());
        index += 1;
    }
    if base.is_some() && !paths.is_empty() {
        return Err(BenchmarkCoveringError::Usage(
            "pass either a base revision or --path values, not both".to_owned(),
        ));
    }
    if !paths.is_empty() {
        return Ok(CoveringArgs::Paths(paths));
    }
    Ok(CoveringArgs::Git {
        base: base.unwrap_or_else(|| "main".to_owned()),
    })
}

fn push_path(paths: &mut Vec<String>, raw: &str) -> Result<(), BenchmarkCoveringError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(BenchmarkCoveringError::Usage(
            "--path requires a nonempty path".to_owned(),
        ));
    }
    paths.push(trimmed.to_owned());
    Ok(())
}

/// The benchmarks covering `paths`, using the same member and C# project rules
/// as [`crate::covering::covering`], ordered with counted targets first.
pub fn covering_benchmarks(
    targets: &[BenchmarkTarget],
    packages: &BTreeMap<String, Package>,
    members: &[(PathBuf, String)],
    dependents: &BTreeMap<String, BTreeMap<String, Use>>,
    projects: &[managed::Project],
    paths: &[String],
) -> Result<BenchmarkCovering, BenchmarkCoveringError> {
    let PathOwners {
        members: changed_members,
        projects: changed_projects,
        mut unowned,
        ..
    } = classify_paths(members, projects, paths);
    let default_profile = resolve_bundled_editor_build_profile(DEFAULT_ENGINE_PROFILE)
        .map_err(|error| BenchmarkCoveringError::DefaultProfile(error.to_string()))?
        .packages;
    let dotnet_library_closure = if changed_projects.is_empty() {
        BTreeSet::new()
    } else {
        managed::project_closure(
            projects
                .iter()
                .filter(|project| project.library)
                .map(|project| project.name.as_str()),
            projects,
        )
    };
    let mut covered_members = BTreeSet::<&str>::new();
    let mut covered_projects = BTreeSet::<&str>::new();
    let mut command_owned_paths = BTreeSet::<&str>::new();
    let mut selected = Vec::new();
    for target in targets {
        let mut direct = false;
        let mut matched = false;
        if let Some(pkg) = target.package.as_deref() {
            if changed_members.contains(pkg) {
                direct = true;
                matched = true;
                covered_members.insert(pkg);
            }
            for &changed in &changed_members {
                if changed == pkg {
                    continue;
                }
                if dependents
                    .get(changed)
                    .is_some_and(|dependents| dependents.contains_key(pkg))
                    && target_activates_dependency(target, pkg, packages, changed, &default_profile)
                {
                    matched = true;
                    covered_members.insert(changed);
                }
            }
            if target.tools.contains_key("dotnet") {
                for &project in &changed_projects {
                    if dotnet_library_closure.contains(project) {
                        matched = true;
                        covered_projects.insert(project);
                    }
                }
            }
        }
        if let Some(project_path) = target.project.as_deref()
            && let Some(project_name) = managed::project_for_path(project_path, projects)
        {
            if changed_projects.contains(project_name) {
                direct = true;
            }
            for reached in managed::project_closure([project_name], projects) {
                if changed_projects.contains(reached) {
                    matched = true;
                    covered_projects.insert(reached);
                }
            }
        }
        if let Some(source) = target.source.as_deref() {
            for path in paths {
                if path_in_source(path, source) {
                    direct = true;
                    matched = true;
                    command_owned_paths.insert(path.as_str());
                }
            }
        }
        if matched {
            let engine_profile = required_engine_profile(target, packages, &default_profile)?;
            selected.push(CoveredBenchmark {
                id: target.id.clone(),
                counted: target.instructions(),
                direct,
                runner: target.runner,
                metric: target.metric.clone(),
                case_count: target.cases.len(),
                capabilities: target.capabilities.clone(),
                engine_profile,
            });
        }
    }
    unowned.retain(|path| !command_owned_paths.contains(path.as_str()));
    selected.sort_by(|left, right| {
        (!left.counted, !left.direct, left.id.as_str()).cmp(&(!right.counted, !right.direct, right.id.as_str()))
    });
    let uncovered_members = changed_members
        .into_iter()
        .filter(|member| !covered_members.contains(member))
        .map(str::to_owned)
        .collect();
    let uncovered_projects = changed_projects
        .into_iter()
        .filter(|project| !covered_projects.contains(project))
        .map(str::to_owned)
        .collect();
    Ok(BenchmarkCovering {
        targets: selected,
        unowned,
        uncovered_members,
        uncovered_projects,
    })
}

fn path_in_source(path: &str, source: &str) -> bool {
    let source = source.trim_end_matches('/');
    path == source || path.starts_with(&format!("{source}/"))
}

fn target_activates_dependency(
    target: &BenchmarkTarget,
    package_name: &str,
    packages: &BTreeMap<String, Package>,
    dependency_name: &str,
    default_profile: &ResolvedEnginePackages,
) -> bool {
    let Some(package) = packages.get(package_name) else {
        return true;
    };
    let matching = package
        .dependencies
        .iter()
        .filter(|dep| dep.path.is_some() && dep.name == dependency_name)
        .collect::<Vec<_>>();
    if matching.is_empty() {
        return false;
    }
    if matching.iter().any(|dep| !dep.optional) {
        return true;
    }
    let active_optional = activated_optional_dependencies(target, package, default_profile);
    matching.iter().any(|dep| {
        let key = dep.rename.as_deref().unwrap_or(dep.name.as_str());
        active_optional.contains(key)
    })
}

fn activated_optional_dependencies(
    target: &BenchmarkTarget,
    package: &Package,
    default_profile: &ResolvedEnginePackages,
) -> BTreeSet<String> {
    let optional_keys = package
        .dependencies
        .iter()
        .filter(|dep| dep.optional)
        .map(|dep| dep.rename.as_deref().unwrap_or(dep.name.as_str()))
        .collect::<BTreeSet<_>>();
    let mut seeds = target.features.clone();
    if let Some(context) = cargo_feature_context_for_crate(&package.name)
        .filter(|&context| generated_default_cargo_features_for_context(context).is_some())
    {
        seeds.extend(scoped_cargo_features(context, default_profile));
    } else if package.features.contains_key("default") {
        seeds.push("default".to_owned());
    }
    let mut visited = BTreeSet::new();
    let mut active_deps = BTreeSet::new();
    let mut pending = seeds;
    while let Some(feature) = pending.pop() {
        if !visited.insert(feature.clone()) {
            continue;
        }
        if optional_keys.contains(feature.as_str()) {
            active_deps.insert(feature.clone());
        }
        let entries = package
            .features
            .get(&feature)
            .or_else(|| target.package_features.get(&feature));
        for entry in entries.into_iter().flatten() {
            if let Some(dep_key) = entry.strip_prefix("dep:") {
                active_deps.insert(dep_key.to_owned());
            } else if let Some((prefix, _)) = entry.split_once('/') {
                if !prefix.ends_with('?') {
                    active_deps.insert(prefix.to_owned());
                }
            } else {
                pending.push(entry.clone());
            }
        }
    }
    active_deps
}

fn required_engine_profile(
    target: &BenchmarkTarget,
    packages: &BTreeMap<String, Package>,
    default_profile: &ResolvedEnginePackages,
) -> Result<Option<String>, BenchmarkCoveringError> {
    let Some(package_name) = target.package.as_deref() else {
        return Ok(None);
    };
    let Some(context) = cargo_feature_context_for_crate(package_name)
        .filter(|&context| generated_default_cargo_features_for_context(context).is_some())
    else {
        return Ok(None);
    };
    let package_features = packages
        .get(package_name)
        .map(|package| &package.features)
        .unwrap_or(&target.package_features);
    let mut activated = BTreeSet::new();
    let mut pending = target.features.clone();
    while let Some(feature) = pending.pop() {
        if !activated.insert(feature.clone()) {
            continue;
        }
        if let Some(entries) = package_features.get(&feature) {
            pending.extend(entries.iter().cloned());
        }
    }
    let requested = catalog()
        .iter()
        .filter(|spec| spec.kind == EnginePackageKind::Optional)
        .filter(|spec| {
            let features = cargo_features_for_package(context, spec.id);
            !features.is_empty() && features.iter().all(|feature| activated.contains(*feature))
        })
        .map(|spec| spec.id)
        .collect::<Vec<_>>();
    let resolved =
        resolve_engine_packages(requested.iter().copied()).map_err(|error| BenchmarkCoveringError::EngineProfile {
            target: target.id.clone(),
            message: error.to_string(),
        })?;
    let missing = resolved
        .enabled()
        .iter()
        .any(|id| !default_profile.contains(id.as_str()));
    Ok(missing.then(|| requested.join(",")))
}

pub fn format_lines(covering: &BenchmarkCovering) -> Vec<String> {
    let mut lines = Vec::with_capacity(covering.targets.len() * 2 + 1);
    let mut counted = 0usize;
    for target in &covering.targets {
        if target.counted {
            counted += 1;
        }
        let unit = if target.case_count == 1 { "case" } else { "cases" };
        lines.push(format!(
            "TARGET\t{}\t{}\t{}\t{} {unit}\tcapabilities={}",
            target.kind_label(),
            target.id,
            target.runner,
            target.case_count,
            target.capabilities.join(","),
        ));
    }
    for target in &covering.targets {
        lines.push(format!("COMMAND\t{}", target.command()));
    }
    let total = covering.targets.len();
    let other = total - counted;
    let noun = if total == 1 { "target" } else { "targets" };
    lines.push(format!("{total} {noun} ({counted} counted, {other} other)"));
    lines
}

fn changed_paths_since(root: &Path, base: &str) -> Result<Vec<String>, BenchmarkCoveringError> {
    let mut paths = BTreeSet::new();
    let queries = [
        vec![
            "diff".to_owned(),
            "-z".to_owned(),
            "--name-only".to_owned(),
            format!("{base}...HEAD"),
            "--".to_owned(),
        ],
        vec![
            "diff".to_owned(),
            "-z".to_owned(),
            "--name-only".to_owned(),
            "HEAD".to_owned(),
            "--".to_owned(),
        ],
        vec![
            "ls-files".to_owned(),
            "-z".to_owned(),
            "--others".to_owned(),
            "--exclude-standard".to_owned(),
        ],
    ];
    for query in queries {
        let output = Command::new("git")
            .current_dir(root)
            .args(&query)
            .output()
            .map_err(|error| BenchmarkCoveringError::GitChangedPaths {
                base: base.to_owned(),
                message: error.to_string(),
            })?;
        if !output.status.success() {
            return Err(BenchmarkCoveringError::GitChangedPaths {
                base: base.to_owned(),
                message: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            });
        }
        for entry in output.stdout.split(|byte| *byte == 0).filter(|entry| !entry.is_empty()) {
            let path = std::str::from_utf8(entry).map_err(|_| BenchmarkCoveringError::GitChangedPaths {
                base: base.to_owned(),
                message: "git returned a non-UTF-8 path".to_owned(),
            })?;
            paths.insert(path.to_owned());
        }
    }
    Ok(paths.into_iter().collect())
}

fn print_help() {
    println!("Usage: just bench covering [BASE] [--path PATH]...");
    println!("List the benchmark targets in benchmarks.toml that cover a change,");
    println!("counted targets first, with ready commands to run them.");
    println!();
    println!("Options:");
    println!("  BASE          Git base revision to diff against (default: main).");
    println!("                Includes committed, uncommitted and untracked non-ignored files.");
    println!("  --path PATH   Root-relative path to cover (repeatable; skips git diff).");
    println!("  -h, --help    Show this help without inspecting the workspace.");
    println!();
    println!("Never runs benchmarks; run the printed commands with just bench run or gate.");
}

/// `acacia-dev-catalog covering-benchmarks [BASE] [--path PATH]...`: prints the
/// benchmark targets covering the changed paths (counted first) and ready
/// `just bench run` commands.
pub fn print(args: &[String]) -> Result<(), BenchmarkCoveringError> {
    let parsed = parse_args(args)?;
    let (paths, base_label) = match parsed {
        CoveringArgs::Help => {
            print_help();
            return Ok(());
        }
        CoveringArgs::Paths(paths) => (paths, None),
        CoveringArgs::Git { base } => {
            let root = acacia_dev_support::workspace_root().map_err(super::CoveringError::from)?;
            let paths = changed_paths_since(&root, &base)?;
            (paths, Some(base))
        }
    };
    if paths.is_empty() {
        if let Some(base) = base_label {
            eprintln!("covering: nothing changed since {base}");
        }
        for line in format_lines(&BenchmarkCovering::default()) {
            println!("{line}");
        }
        return Ok(());
    }
    let root = acacia_dev_support::workspace_root().map_err(super::CoveringError::from)?;
    let metadata = acacia_dev_support::workspace_metadata(&root).map_err(super::CoveringError::from)?;
    let registry = BenchmarkRegistry::load(&root)?;
    let members = members(&root, &metadata)?;
    let dependents = dependents(&metadata);
    let projects = managed::projects(&root, &members).map_err(super::CoveringError::from)?;
    let targets: Vec<BenchmarkTarget> = registry.targets.values().cloned().collect();
    let covered = covering_benchmarks(
        &targets,
        &registry.cargo.packages,
        &members,
        &dependents,
        &projects,
        &paths,
    )?;
    for path in &covered.unowned {
        eprintln!("covering: no workspace member or C# project holds {path}; choose benchmarks by hand");
    }
    for member in &covered.uncovered_members {
        eprintln!("covering: no benchmark covers crate {member}");
    }
    for project in &covered.uncovered_projects {
        eprintln!("covering: no benchmark covers C# project {project}");
    }
    for line in format_lines(&covered) {
        println!("{line}");
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/covering/benchmarks.rs"]
mod tests;
