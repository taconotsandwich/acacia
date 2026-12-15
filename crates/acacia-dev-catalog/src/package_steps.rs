//! The step package rule: a step's cargo command turns on only the engine
//! packages its selected crates own, with what they require, and the ones its
//! `packages` metadata names, so a broken package breaks only its own steps.
//!
//! It never blocks planning: `acacia-dev-catalog package-steps` runs it inside
//! the `fast.engine-package-sync` step, and the catalog does not.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, io,
    path::{Path, PathBuf},
};

use acacia_dev_support::WorkspaceRootError;
use acacia_engine_packages::{
    EDITOR_CORE_PACKAGE, EnginePackageKind, EnginePackageSpec, REQUIRED_ENGINE_PACKAGE,
    cargo_workspace::{CargoWorkspace, CargoWorkspaceError, FeatureSelection},
    catalog, resolve_engine_packages,
};
use serde_json::json;

use crate::{
    cargo_selection::{CargoSelectionCommand, CargoSelectionError, CargoTargetSelector, cargo_command_selection},
    step_catalog::{CatalogStep, EVERY_PACKAGE, StepCatalogError, named_steps},
};

#[derive(Debug)]
pub enum PackageStepsError {
    WorkspaceRoot(WorkspaceRootError),
    CargoWorkspace(CargoWorkspaceError),
    Catalog(Box<StepCatalogError>),
    ReadRecipes { path: PathBuf, source: io::Error },
    CreateReportDir { path: PathBuf, source: io::Error },
    SerializeReport(serde_json::Error),
    WriteReport { path: PathBuf, source: io::Error },
    Violations { failing: usize, checked: usize },
}

impl fmt::Display for PackageStepsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WorkspaceRoot(error) => error.fmt(f),
            Self::CargoWorkspace(error) => error.fmt(f),
            Self::Catalog(error) => error.fmt(f),
            Self::ReadRecipes { path, source } => write!(f, "read {}: {source}", path.display()),
            Self::CreateReportDir { path, source } => write!(f, "create {}: {source}", path.display()),
            Self::SerializeReport(error) => error.fmt(f),
            Self::WriteReport { path, source } => write!(f, "write {}: {source}", path.display()),
            Self::Violations { failing, checked } => write!(
                f,
                "package-steps: {failing} of {checked} steps turn on packages they do not own or name; the list is in {VIOLATIONS}"
            ),
        }
    }
}

impl std::error::Error for PackageStepsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::WorkspaceRoot(error) => Some(error),
            Self::CargoWorkspace(error) => Some(error),
            Self::Catalog(error) => Some(error.as_ref()),
            Self::ReadRecipes { source, .. }
            | Self::CreateReportDir { source, .. }
            | Self::WriteReport { source, .. } => Some(source),
            Self::SerializeReport(error) => Some(error),
            Self::Violations { .. } => None,
        }
    }
}

impl From<WorkspaceRootError> for PackageStepsError {
    fn from(error: WorkspaceRootError) -> Self {
        Self::WorkspaceRoot(error)
    }
}

impl From<CargoWorkspaceError> for PackageStepsError {
    fn from(error: CargoWorkspaceError) -> Self {
        Self::CargoWorkspace(error)
    }
}

impl From<StepCatalogError> for PackageStepsError {
    fn from(error: StepCatalogError) -> Self {
        Self::Catalog(Box::new(error))
    }
}

#[derive(Debug)]
pub(crate) enum RequestError {
    Selection(CargoSelectionError),
    ManifestPathWithoutPackage,
}

impl fmt::Display for RequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Selection(error) => error.fmt(f),
            Self::ManifestPathWithoutPackage => f.write_str("the rule reads `-p`, not `--manifest-path`"),
        }
    }
}

/// The most packages a step tests: one, or the meeting of two.
const MOST_TESTED: usize = 2;

/// The wrapper that runs its command with the Android NDK's compilers.
const ANDROID_NDK: &str = ".config/just/android-ndk";

/// Where `package-steps` writes the violations, under the workspace root.
pub const VIOLATIONS: &str = "target/step-package-rule/violations.json";

/// What one step's cargo command turns on, by engine package.
#[derive(Debug, Eq, PartialEq)]
pub struct StepPackages {
    pub id: String,
    pub selected: Vec<String>,
    /// The optional packages owning a crate it compiles.
    pub on: BTreeSet<String>,
    /// The packages its selected crates own, with what they require.
    pub own: BTreeSet<String>,
    /// Its `packages` metadata.
    pub named: Vec<String>,
    /// What it turns on beyond `own`.
    pub extra: BTreeSet<String>,
    /// What to change, none when it passes.
    pub problems: Vec<String>,
}

/// The build a cargo command asks for.
#[derive(Debug)]
pub(crate) struct Request {
    pub(crate) selected: Vec<String>,
    /// Whether it builds every member: `--workspace`, or no `-p`.
    pub(crate) workspace: bool,
    selection: FeatureSelection,
    pub(crate) dev_dependencies: bool,
}

/// What `step` turns on, or `None` when its tool runs no cargo command that
/// compiles a package selection.
pub fn check_step(workspace: &CargoWorkspace, step: &CatalogStep) -> Option<StepPackages> {
    let request = request(&step.command)?;
    let mut packages = StepPackages {
        id: step.id.clone(),
        selected: Vec::new(),
        on: BTreeSet::new(),
        own: BTreeSet::new(),
        named: step.packages.clone(),
        extra: BTreeSet::new(),
        problems: Vec::new(),
    };
    if step.packages == [EVERY_PACKAGE] {
        return Some(packages);
    }
    let request = match request {
        Ok(request) => request,
        Err(error) => {
            packages.problems.push(format!("read its cargo command: {error}"));
            return Some(packages);
        }
    };
    packages.selected.clone_from(&request.selected);
    if request.workspace {
        packages.problems.push(format!(
            "it compiles the whole workspace: say `packages={EVERY_PACKAGE}`"
        ));
        return Some(packages);
    }
    if let Err(error) = judge(workspace, &request, &mut packages) {
        packages.problems.push(error);
    }
    Some(packages)
}

/// Fills in what the request turns on and what breaks the rule.
fn judge(workspace: &CargoWorkspace, request: &Request, packages: &mut StepPackages) -> Result<(), String> {
    let owners = owners();
    let mut roots = BTreeSet::new();
    let mut direct = BTreeSet::new();
    let mut selected_owners = Vec::new();
    for name in &request.selected {
        let mut optional = BTreeSet::new();
        for spec in owners.get(name.as_str()).into_iter().flatten() {
            roots.insert(spec.id);
            if spec.kind == EnginePackageKind::Optional {
                direct.insert(spec.id);
                optional.insert(spec.id);
            }
            if spec.editor_crates.contains(&name.as_str()) {
                roots.insert(EDITOR_CORE_PACKAGE);
            }
        }
        selected_owners.push(optional);
    }
    packages.own = closure(roots.iter().copied())?;
    let named = packages.named.iter().map(String::as_str).collect::<BTreeSet<_>>();
    let allowed = closure(packages.own.iter().map(String::as_str).chain(named.iter().copied()))?;
    let selected = request.selected.iter().map(String::as_str).collect::<Vec<_>>();
    let compiled = workspace
        .compiled_crates(&selected, &request.selection, request.dev_dependencies)
        .map_err(|error| format!("resolve its features: {error}"))?;
    for name in compiled.keys() {
        let owners_of = owners.get(name.as_str()).map(Vec::as_slice).unwrap_or(&[]);
        let has_allowed_owner = owners_of.iter().any(|spec| allowed.contains(spec.id));
        let optional = owners_of
            .iter()
            .filter(|spec| spec.kind == EnginePackageKind::Optional)
            .map(|spec| spec.id)
            .collect::<BTreeSet<_>>();
        // A crate packages share is on with any owner the step allows, including
        // a required co-owner that satisfies it without turning on optional
        // co-owners.
        let on = if has_allowed_owner {
            optional.into_iter().filter(|id| allowed.contains(*id)).collect()
        } else {
            optional
        };
        packages.on.extend(on.into_iter().map(str::to_owned));
    }
    packages.extra = packages.on.difference(&packages.own).cloned().collect();

    let beyond = packages
        .on
        .iter()
        .filter(|id| !allowed.contains(*id))
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    if !beyond.is_empty() {
        let meeting = direct
            .iter()
            .chain(&named)
            .chain(&beyond)
            .copied()
            .collect::<BTreeSet<_>>();
        let naming = if tested_package_count(&selected_owners, &meeting) <= MOST_TESTED {
            ", or name them in `packages=` if the step tests where they meet"
        } else {
            ""
        };
        packages.problems.push(format!(
            "it turns on {}, which it neither owns nor names: drop the features that do, from --no-default-features up{naming}",
            list(beyond.iter().copied())
        ));
    }
    let stale = named
        .iter()
        .copied()
        .filter(|id| !packages.on.contains(*id))
        .collect::<Vec<_>>();
    if !stale.is_empty() {
        packages.problems.push(format!(
            "its command does not turn on {}: drop them from `packages=`",
            list(stale.iter().copied())
        ));
    }
    let tested = direct.iter().chain(&named).copied().collect::<BTreeSet<_>>();
    if tested_package_count(&selected_owners, &tested) > MOST_TESTED {
        packages.problems.push(format!(
            "it tests {}: a step tests one package or the meeting of two, so split it",
            list(tested.iter().copied())
        ));
    }
    Ok(())
}

/// Owners of one selected crate are one code unit, including when selected
/// crates share an owner. Other named packages each remain a separate unit.
fn tested_package_count(selected: &[BTreeSet<&str>], packages: &BTreeSet<&str>) -> usize {
    let mut units = packages.iter().map(|id| BTreeSet::from([*id])).collect::<Vec<_>>();
    for owners in selected {
        let mut shared = BTreeSet::new();
        units.retain(|unit| {
            if owners.is_disjoint(unit) {
                true
            } else {
                shared.extend(unit.iter().copied());
                false
            }
        });
        if !shared.is_empty() {
            units.push(shared);
        }
    }
    units.len()
}

/// The catalog's packages by the crates they own.
fn owners() -> BTreeMap<&'static str, Vec<&'static EnginePackageSpec>> {
    let mut owners = BTreeMap::<_, Vec<_>>::new();
    for spec in catalog() {
        for name in spec.crates {
            owners.entry(*name).or_default().push(spec);
        }
    }
    owners
}

/// `ids`, the packages they require, and the required package.
fn closure<'a>(ids: impl IntoIterator<Item = &'a str>) -> Result<BTreeSet<String>, String> {
    let ids = ids
        .into_iter()
        .filter(|id| *id != REQUIRED_ENGINE_PACKAGE)
        .collect::<BTreeSet<_>>();
    resolve_engine_packages(ids)
        .map(|resolved| resolved.enabled().iter().cloned().collect())
        .map_err(|error| error.to_string())
}

fn list<'a>(ids: impl Iterator<Item = &'a str>) -> String {
    let ids = ids.collect::<Vec<_>>();
    if ids.is_empty() { "-".to_owned() } else { ids.join(",") }
}

/// The build a step's tool asks Cargo for, or `None` when it runs no cargo
/// subcommand that compiles a package selection.
pub(crate) fn request(command: &[String]) -> Option<Result<Request, RequestError>> {
    let mut words = command.iter().map(String::as_str).collect::<Vec<_>>();
    if words.first() == Some(&ANDROID_NDK) {
        words.remove(0);
    }
    let (program, mut rest) = words.split_first()?;
    if *program != "cargo" {
        return None;
    }
    loop {
        match rest {
            [option, _, tail @ ..] if matches!(*option, "--config" | "-Z" | "--color") => {
                rest = tail;
            }
            [option, tail @ ..]
                if option.starts_with('+')
                    || matches!(
                        *option,
                        "--locked" | "--offline" | "--frozen" | "-q" | "--quiet" | "-v" | "--verbose"
                    ) =>
            {
                rest = tail;
            }
            _ => break,
        }
    }
    let (command, prefix, args, tests) = match rest {
        ["test" | "t", args @ ..] => (CargoSelectionCommand::Test, &["test"][..], args, true),
        ["nextest", "run", args @ ..] => (CargoSelectionCommand::Test, &["nextest", "run"][..], args, true),
        ["bench", args @ ..] => (CargoSelectionCommand::Test, &["test"][..], args, true),
        ["build" | "b", args @ ..] | ["run" | "r", args @ ..] => {
            (CargoSelectionCommand::Build, &["build"][..], args, false)
        }
        ["check" | "c", args @ ..] | ["doc" | "d", args @ ..] => {
            (CargoSelectionCommand::Check, &["check"][..], args, false)
        }
        ["clippy", args @ ..] => (CargoSelectionCommand::Clippy, &["clippy"][..], args, false),
        _ => return None,
    };
    let args = args
        .iter()
        .position(|arg| *arg == "--")
        .map_or(args, |separator| &args[..separator]);
    let line = prefix.iter().chain(args).copied().collect::<Vec<_>>();
    Some(
        cargo_command_selection(command, &line)
            .map_err(RequestError::Selection)
            .and_then(|selection| {
                let cargo = selection.cargo;
                if cargo.packages.is_empty() && cargo.manifest_path.is_some() {
                    return Err(RequestError::ManifestPathWithoutPackage);
                }
                Ok(Request {
                    selected: cargo.packages.iter().map(|name| (*name).to_owned()).collect(),
                    workspace: cargo.workspace || cargo.all_packages || cargo.packages.is_empty(),
                    selection: FeatureSelection {
                        default_features: !cargo.no_default_features,
                        all_features: cargo.all_features,
                        features: cargo
                            .features
                            .iter()
                            .flat_map(|raw| raw.split([',', ' ']))
                            .filter(|feature| !feature.is_empty())
                            .map(str::to_owned)
                            .collect(),
                    },
                    dev_dependencies: tests
                        || cargo.targets.iter().any(|target| {
                            matches!(
                                target,
                                CargoTargetSelector::Tests
                                    | CargoTargetSelector::IntegrationTest(_)
                                    | CargoTargetSelector::Benches
                                    | CargoTargetSelector::Bench(_)
                                    | CargoTargetSelector::Examples
                                    | CargoTargetSelector::Example(_)
                                    | CargoTargetSelector::AllTargets
                            )
                        }),
                })
            }),
    )
}

/// Each step id's recipe file, by the `id=` metadata in the files under
/// `.config/just/verify`.
fn recipe_files(root: &Path) -> Result<BTreeMap<String, String>, PackageStepsError> {
    let folder = root.join(".config/just/verify");
    let mut files = std::fs::read_dir(&folder)
        .map_err(|source| PackageStepsError::ReadRecipes {
            path: folder.clone(),
            source,
        })?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|source| PackageStepsError::ReadRecipes {
            path: folder.clone(),
            source,
        })?;
    files.retain(|path| path.extension().is_some_and(|extension| extension == "just"));
    files.sort();
    let mut recipes = BTreeMap::new();
    for path in files {
        let text = std::fs::read_to_string(&path).map_err(|source| PackageStepsError::ReadRecipes {
            path: path.clone(),
            source,
        })?;
        let file = path.strip_prefix(root).unwrap_or(&path).display().to_string();
        for (_, tail) in text.match_indices("\"id=").map(|(at, _)| text.split_at(at + 4)) {
            if let Some((id, _)) = tail.split_once('"') {
                recipes.insert(id.to_owned(), file.clone());
            }
        }
    }
    Ok(recipes)
}

/// How many of `steps` the rule checks, and the ones that break it.
pub fn check_steps(workspace: &CargoWorkspace, steps: &[CatalogStep]) -> (usize, Vec<StepPackages>) {
    let checked = steps
        .iter()
        .filter_map(|step| check_step(workspace, step))
        .collect::<Vec<_>>();
    let count = checked.len();
    (
        count,
        checked.into_iter().filter(|step| !step.problems.is_empty()).collect(),
    )
}

/// `acacia-dev-catalog package-steps`: prints a line for each step that
/// breaks the rule, writes them all to [`VIOLATIONS`], and fails if any
/// does.
pub fn package_steps() -> Result<(), PackageStepsError> {
    let root = acacia_dev_support::workspace_root()?;
    let workspace = CargoWorkspace::read(&root)?;
    let steps = named_steps(&root)?;
    let recipes = recipe_files(&root)?;
    let (checked, violations) = check_steps(&workspace, &steps);
    let entries = violations
        .iter()
        .map(|step| {
            json!({
                "id": step.id,
                "recipe": recipes.get(&step.id),
                "selected": step.selected,
                "on": step.on,
                "own": step.own,
                "named": step.named,
                "extra": step.extra,
                "problems": step.problems,
            })
        })
        .collect::<Vec<_>>();
    let report = json!({
        "checked": checked,
        "passing": checked - violations.len(),
        "failing": violations.len(),
        "violations": entries,
    });
    let path = root.join(VIOLATIONS);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|source| PackageStepsError::CreateReportDir {
            path: folder.to_path_buf(),
            source,
        })?;
    }
    let text = serde_json::to_string_pretty(&report).map_err(PackageStepsError::SerializeReport)?;
    std::fs::write(&path, text + "\n").map_err(|source| PackageStepsError::WriteReport { path, source })?;
    for step in &violations {
        println!(
            "{}: selected {} on {} own {} named {}: {}",
            step.id,
            list(step.selected.iter().map(String::as_str)),
            list(step.on.iter().map(String::as_str)),
            list(step.own.iter().map(String::as_str)),
            list(step.named.iter().map(String::as_str)),
            step.problems.join("; ")
        );
    }
    if violations.is_empty() {
        println!("package-steps: {checked} steps turn on only their own packages and the ones they name");
        Ok(())
    } else {
        Err(PackageStepsError::Violations {
            failing: violations.len(),
            checked,
        })
    }
}

#[cfg(test)]
#[path = "tests/package_steps/mod.rs"]
mod tests;
