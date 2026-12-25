//! The verifier step catalog, read from the justfile's `verify` recipes: a
//! recipe with `id` metadata is a step, and a recipe with `rows` metadata
//! expands to the rows its family generates.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use acacia_engine_packages::ResolvedEnginePackages;

use crate::{
    cargo_inventory::CargoInventory,
    rows::{self, Row},
};

#[path = "step_catalog/body.rs"]
mod body;
#[path = "step_catalog/build_folder.rs"]
mod build_folder;
#[path = "step_catalog/build_group.rs"]
mod build_group;
#[path = "step_catalog/cargo_test.rs"]
mod cargo_test;
#[path = "step_catalog/dump.rs"]
mod dump;
#[path = "step_catalog/error.rs"]
mod error;
#[path = "step_catalog/fixture_env.rs"]
mod fixture_env;
#[path = "step_catalog/guard.rs"]
mod guard;
#[path = "step_catalog/omissions.rs"]
mod omissions;
#[path = "step_catalog/recipe_error.rs"]
mod recipe_error;

pub use recipe_error::RecipeError;

pub use build_group::{StepGroup, build_groups, print_build_groups};
pub use cargo_test::{CargoTest, cargo_tests};
pub use dump::recipe_lines;
pub use error::StepCatalogError;
pub use guard::validate as validate_cargo_test_targets;
pub use omissions::target_matches;

/// One verifier step.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CatalogStep {
    pub id: String,
    /// The tiers that run it: its recipe's groups.
    pub tiers: Vec<String>,
    /// Where it runs: the step runner's host gate.
    pub host: String,
    /// The capabilities it needs, each a `probe::<kind>` recipe the step
    /// runner checks before it, in order.
    pub probes: Vec<String>,
    pub needs: Vec<String>,
    /// What it holds while it runs: steps that share a resource never run at
    /// once.
    pub resources: Vec<String>,
    /// The runner kind whose zero-test guard judges it.
    pub kind: Option<String>,
    /// The engine packages it tests beyond its crates' own: catalog ids, or
    /// `every`.
    pub packages: Vec<String>,
    /// The engine packages the staged Play child must be built with for the
    /// projects its tests play.
    pub play_packages: Vec<String>,
    /// Whether `profile=full` restricts this step to the full engine profile.
    pub profile_full: bool,
    /// Whether an active engine profile rewrote `command` and `lines`.
    pub rewritten: bool,
    /// Why an active engine profile leaves this step out (`full only` or
    /// `outside profile`).
    pub left_out_reason: Option<String>,
    pub env: BTreeMap<String, EnvValue>,
    pub unset: Vec<String>,
    /// The program, then its arguments.
    pub command: Vec<String>,
    /// Every line it runs, one word per entry: the outputs it removes, the
    /// tool line with any wrapper around the command, and the check line.
    pub lines: Vec<Vec<String>>,
    /// The steps that finish before it starts.
    pub dependencies: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EnvValue {
    Literal(String),
    /// A path relative to the workspace root.
    Workspace(String),
}

// The gates .config/just/run-steps accepts.
const HOSTS: &[&str] = &[
    "any",
    "per-host",
    "any-dev-only-host",
    "dev-only-host",
    "web",
    "no-std",
    "net",
    "ui",
    "macos",
    "macos-aarch64",
    "linux",
    "linux-aarch64",
    "linux-x86_64",
    "windows",
    "android",
    "android-ndk",
    "ios",
];
const KINDS: &[&str] = &["libtest", "nextest", "dotnet"];
/// The `packages` value of a step that tests every engine package.
pub const EVERY_PACKAGE: &str = "every";
/// The fixture environment of a step whose tests start the staged Play child.
const PLAY_CHILD_FIXTURE: &str = "play-child";
pub const RESOURCES: &[&str] = &[
    "acacia-bindgen-bin",
    "acacia-cli-bin",
    "acacia-dev-packages-bin",
    "acacia-dev-test-bin",
    "acacia-import-worker-bin",
    "acacia-play-child-bin",
    "acacia-runtime-bin",
    "acacia-validation-bin",
    "audio-device",
    "dotnet-output",
    "feature-coverage",
    "gpu",
    "nostd-host",
    "project-play-build",
    "runtime-wasm",
    "server-images",
    "target-device",
    "ui-session",
];

impl CatalogStep {
    pub fn program(&self) -> &str {
        &self.command[0]
    }

    pub fn args(&self) -> Vec<&str> {
        self.command[1..].iter().map(String::as_str).collect()
    }

    /// Whether it needs the capability `probe::<kind>` checks.
    pub fn needs_probe(&self, kind: &str) -> bool {
        self.probes.iter().any(|probe| probe == kind)
    }

    /// The environment its evidence needs: a graphical session a probe of it
    /// asks for, else its host, `headless` for `any` or `per-host` and
    /// `dev-only-host` for `any-dev-only-host`.
    pub fn required_environment(&self) -> &'static str {
        if let Some(session) = ["linux-kde-gui", "macos-gui"]
            .into_iter()
            .find(|session| self.needs_probe(session))
        {
            return session;
        }
        match self.host.as_str() {
            "any" | "per-host" => "headless",
            "any-dev-only-host" => "dev-only-host",
            host => HOSTS
                .iter()
                .copied()
                .find(|known| *known == host)
                .unwrap_or_else(|| panic!("step `{}`: unknown host `{host}`", self.id)),
        }
    }

    /// Whether it runs tests: a test command that is not `--no-run`, or a
    /// Kani proof.
    pub fn is_test_bearing(&self) -> bool {
        let command = body::cargo_words(&self.command);
        let args = &command[1..];
        match (self.program(), args) {
            ("cargo", ["test", ..] | ["nextest", "run", ..]) | ("dotnet", ["test", ..]) => !args
                .iter()
                .take_while(|arg| **arg != "--")
                .any(|arg| *arg == "--no-run"),
            ("cargo", ["run", "-p", "acacia-dev-formal", "--", "kani", ..]) => true,
            _ => false,
        }
    }

    /// Its environment, the names it unsets, and its command, one per word.
    pub fn command_words(&self) -> Vec<String> {
        let mut words = self
            .env
            .iter()
            .map(|(key, value)| match value {
                EnvValue::Literal(value) => format!("{key}={value}"),
                EnvValue::Workspace(path) => format!("{key}=<workspace>/{path}"),
            })
            .collect::<Vec<_>>();
        words.extend(self.unset.iter().map(|key| format!("{key}=<unset>")));
        words.extend(self.command.iter().cloned());
        words
    }
}

type CachedCatalogKey = (PathBuf, Option<String>);

static CATALOG: Mutex<BTreeMap<CachedCatalogKey, Vec<CatalogStep>>> = Mutex::new(BTreeMap::new());

/// The steps of the justfile at `root`, in recipe order with each rows recipe
/// expanded in place.
pub fn catalog_steps(root: &Path) -> Result<Vec<CatalogStep>, StepCatalogError> {
    let profile_env = std::env::var(crate::engine_profile::ACACIA_ENGINE_PROFILE).ok();
    let key = (root.to_path_buf(), profile_env);
    if let Some(steps) = CATALOG
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&key)
        .cloned()
    {
        return Ok(steps);
    }
    let steps = load(root)?;
    CATALOG
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(key, steps.clone());
    Ok(steps)
}

pub fn live_catalog_steps() -> Vec<CatalogStep> {
    catalog_steps(&acacia_dev_support::workspace_root().unwrap()).unwrap()
}

fn load(root: &Path) -> Result<Vec<CatalogStep>, StepCatalogError> {
    let profile = crate::engine_profile::active_profile()?;
    parse(root, &dump::read(root)?, &fixture_env::load()?, profile.as_ref())
}

/// The steps of each root as their recipes write them. A parse runs `just`
/// and reads the workspace's cargo metadata, and a test reads the catalog
/// many times.
static FULL_CATALOGS: Mutex<BTreeMap<PathBuf, Vec<CatalogStep>>> = Mutex::new(BTreeMap::new());

/// The steps `catalog_steps` gives under the full engine profile, whatever
/// profile this process runs under: each step as its recipe writes it.
pub fn full_catalog_steps(root: &Path) -> Result<Vec<CatalogStep>, StepCatalogError> {
    if let Some(steps) = FULL_CATALOGS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(root)
        .cloned()
    {
        return Ok(steps);
    }
    let steps = parse(root, &dump::read(root)?, &fixture_env::load()?, None)?;
    FULL_CATALOGS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(root.to_path_buf(), steps.clone());
    Ok(steps)
}

pub fn named_steps(root: &Path) -> Result<Vec<CatalogStep>, StepCatalogError> {
    parse_steps(root, &dump::read(root)?, false, &fixture_env::load()?, None)
}

/// The steps with each rows recipe expanded, rewritten for `profile` when it
/// is narrower than `full`: the caller names the profile, so a parse never
/// depends on the process environment.
fn parse(
    root: &Path,
    dump: &dump::Dump,
    fixtures: &fixture_env::Definitions,
    profile: Option<&ResolvedEnginePackages>,
) -> Result<Vec<CatalogStep>, StepCatalogError> {
    parse_steps(root, dump, true, fixtures, profile)
}

fn parse_steps(
    root: &Path,
    dump: &dump::Dump,
    expand_rows: bool,
    fixtures: &fixture_env::Definitions,
    profile: Option<&ResolvedEnginePackages>,
) -> Result<Vec<CatalogStep>, StepCatalogError> {
    let module = dump.verify_module()?;
    let ids = module
        .recipes
        .iter()
        .map(|(name, recipe)| Ok((name.as_str(), dump::attributes(name, recipe)?)))
        .collect::<Result<Vec<_>, StepCatalogError>>()?;
    let step_ids = ids
        .iter()
        .filter_map(|(name, attributes)| Some((*name, attributes.metadata.get("id")?.as_str())))
        .collect::<BTreeMap<_, _>>();
    let mut inventory = None;
    let mut steps = Vec::new();
    let mut groups_recipes = Vec::new();
    for (name, attributes) in &ids {
        let recipe = &module.recipes[*name];
        if attributes.metadata.contains_key("id") {
            steps.push(recipe_step(name, recipe, attributes, &step_ids, fixtures)?);
        } else if let Some(source) = attributes.metadata.get("groups") {
            groups_recipe(name, recipe, attributes, source)?;
            groups_recipes.push(*name);
        } else if let Some(family) = attributes.metadata.get("rows").filter(|_| expand_rows) {
            let family = rows_family(name, recipe, attributes, family)?;
            if inventory.is_none() {
                inventory = Some(CargoInventory::workspace(root)?);
            }
            let inventory = inventory.as_ref().expect("the inventory was just loaded");
            for row in family.rows(root, inventory)? {
                let mut step = row_step(&row);
                step.needs
                    .extend(acacia_dev_support::step_needs::parse(attributes.metadata.get("needs"))?);
                step.needs.sort();
                step.needs.dedup();
                steps.push(step);
            }
        }
    }
    if let [_, second, ..] = groups_recipes.as_slice() {
        return Err(StepCatalogError::MultipleGroupsRecipes {
            second: (*second).to_owned(),
            first: groups_recipes[0].to_owned(),
        });
    }
    let mut seen = BTreeSet::new();
    for step in &steps {
        if !seen.insert(step.id.as_str()) {
            return Err(StepCatalogError::DuplicateStepId { id: step.id.clone() });
        }
    }
    for step in &steps {
        if let Some(missing) = step
            .dependencies
            .iter()
            .find(|dependency| !seen.contains(dependency.as_str()))
        {
            return Err(StepCatalogError::UnknownDependency {
                step_id: step.id.clone(),
                dependency: missing.clone(),
            });
        }
    }
    if let Some(profile) = profile
        && !crate::engine_profile::is_full_profile(profile)
    {
        if inventory.is_none() {
            inventory = Some(CargoInventory::workspace(root)?);
        }
        let inventory = inventory.as_ref().expect("the inventory was just loaded");
        crate::engine_profile::apply_to_steps(&mut steps, root, inventory, profile)?;
    }
    Ok(steps)
}

fn host_tier(host: &str) -> &str {
    match host {
        "per-host" => "host",
        host if host.starts_with("linux") => "linux",
        host if host.starts_with("macos") => "macos",
        host if host.starts_with("android") => "android",
        host => host,
    }
}

fn recipe_step(
    name: &str,
    recipe: &dump::Recipe,
    attributes: &dump::Attributes,
    step_ids: &BTreeMap<&str, &str>,
    fixtures: &fixture_env::Definitions,
) -> Result<CatalogStep, RecipeError> {
    let what = format!("recipe `verify::{name}`");
    recipe.check_plain(&what)?;
    let metadata = &attributes.metadata;
    let id = &metadata["id"];
    if !rows::valid_step_id(id) {
        return Err(RecipeError::InvalidStepId {
            recipe: what,
            id: id.clone(),
        });
    }
    if let Some(other) = ["rows", "groups"].into_iter().find(|key| metadata.contains_key(*key)) {
        return Err(RecipeError::ConflictingRecipeKind { recipe: what, other });
    }
    let Some(host) = metadata.get("host").cloned() else {
        return Err(RecipeError::MissingHost { recipe: what });
    };
    if !HOSTS.contains(&host.as_str()) {
        return Err(RecipeError::InvalidHost { recipe: what, host });
    }
    let probes = metadata
        .get("probe")
        .map(|kinds| kinds.split(',').map(str::to_owned).collect::<Vec<_>>())
        .unwrap_or_default();
    for (index, kind) in probes.iter().enumerate() {
        if kind.is_empty() {
            return Err(RecipeError::EmptyProbeKind { recipe: what });
        }
        if probes[..index].contains(kind) {
            return Err(RecipeError::DuplicateProbe {
                recipe: what,
                kind: kind.clone(),
            });
        }
    }
    let resources = metadata
        .get("resource")
        .map(|names| names.split(',').map(str::to_owned).collect::<Vec<_>>())
        .unwrap_or_default();
    for (index, name) in resources.iter().enumerate() {
        if !RESOURCES.contains(&name.as_str()) {
            return Err(RecipeError::InvalidResource {
                recipe: what,
                resource: name.clone(),
            });
        }
        if resources[..index].contains(name) {
            return Err(RecipeError::DuplicateResource {
                recipe: what,
                resource: name.clone(),
            });
        }
    }
    let kind = metadata.get("kind").cloned();
    if let Some(kind) = kind.as_deref().filter(|kind| !KINDS.contains(kind)) {
        return Err(RecipeError::InvalidKind {
            recipe: what,
            kind: kind.to_owned(),
        });
    }
    let packages = match metadata.get("packages") {
        Some(ids) if ids == EVERY_PACKAGE => vec![ids.clone()],
        Some(ids) if ids.split(',').any(|id| id == EVERY_PACKAGE) => {
            return Err(RecipeError::AllPackagesWithOthers { recipe: what });
        }
        ids => catalog_packages(&what, ids)?,
    };
    let play_packages = catalog_packages(&what, metadata.get("play-packages"))?;
    let stages_play_child = metadata
        .get("fixtures")
        .is_some_and(|names| names.split(',').any(|name| name == PLAY_CHILD_FIXTURE));
    if !play_packages.is_empty() && !stages_play_child {
        return Err(RecipeError::PlayPackagesWithoutPlayChild { recipe: what });
    }
    let profile_full = match metadata.get("profile").map(String::as_str) {
        None => false,
        Some("full") => true,
        Some(other) => {
            return Err(RecipeError::InvalidProfile {
                recipe: what,
                profile: other.to_owned(),
            });
        }
    };
    if recipe.dependencies.len() > recipe.priors {
        return Err(RecipeError::PostDependenciesUnsupported { recipe: what });
    }
    let dependencies = recipe
        .dependencies
        .iter()
        .map(|dependency| {
            if !dependency.arguments.is_empty() {
                return Err(RecipeError::DependencyWithArguments {
                    recipe: what.clone(),
                    dependency: dependency.recipe.clone(),
                });
            }
            step_ids
                .get(dependency.recipe.as_str())
                .map(|id| (*id).to_owned())
                .ok_or_else(|| RecipeError::NonStepDependency {
                    recipe: what.clone(),
                    dependency: dependency.recipe.clone(),
                })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut env = fixture_env::resolve(&what, metadata.get("fixtures").map(String::as_str), fixtures)?;
    env.extend(
        attributes
            .env
            .iter()
            .map(|(key, value)| Ok((key.clone(), dump::env_value(&what, key, value)?)))
            .collect::<Result<BTreeMap<_, _>, RecipeError>>()?,
    );
    let body = body::split(&what, &recipe.lines(&what)?)?;
    let mut tiers = attributes.groups.clone();
    let tier = host_tier(&host).to_owned();
    if !tiers.contains(&tier) {
        tiers.push(tier);
    }
    Ok(CatalogStep {
        id: id.clone(),
        tiers,
        host,
        probes,
        needs: acacia_dev_support::step_needs::parse(metadata.get("needs"))
            .map_err(|source| RecipeError::StepNeeds { recipe: what, source })?,
        resources,
        kind,
        packages,
        play_packages,
        profile_full,
        rewritten: false,
        left_out_reason: None,
        env,
        unset: body.unset,
        command: body.command,
        lines: body.lines,
        dependencies,
    })
}

/// The catalog packages a metadata list names, each once.
fn catalog_packages(what: &str, ids: Option<&String>) -> Result<Vec<String>, RecipeError> {
    let packages = ids
        .map(|ids| ids.split(',').map(str::to_owned).collect::<Vec<_>>())
        .unwrap_or_default();
    for (index, id) in packages.iter().enumerate() {
        if acacia_engine_packages::package_spec(id).is_none() {
            return Err(RecipeError::UnknownPackage {
                recipe: what.to_owned(),
                package: id.clone(),
            });
        }
        if packages[..index].contains(id) {
            return Err(RecipeError::DuplicatePackage {
                recipe: what.to_owned(),
                package: id.clone(),
            });
        }
    }
    Ok(packages)
}

fn rows_family(
    name: &str,
    recipe: &dump::Recipe,
    attributes: &dump::Attributes,
    family: &str,
) -> Result<&'static rows::Family, StepCatalogError> {
    let what = format!("recipe `verify::{name}`");
    recipe.check_plain(&what)?;
    if let Some(key) = attributes.metadata.keys().find(|key| *key != "rows" && *key != "needs") {
        return Err(RecipeError::ExtraRowsMetadata {
            recipe: what,
            key: key.clone(),
        }
        .into());
    }
    acacia_dev_support::step_needs::parse(attributes.metadata.get("needs"))?;
    let family = rows::family(family).ok_or_else(|| RecipeError::UnknownRowsFamily {
        recipe: what.clone(),
        family: family.to_owned(),
    })?;
    let expected = format!("@cargo run --quiet -p acacia-dev-catalog --locked -- {}", family.name);
    if recipe.lines(&what)? != [expected.as_str()] {
        return Err(RecipeError::UnexpectedRowsCommand { recipe: what, expected }.into());
    }
    Ok(family)
}

/// Checks the recipe that prints each grouped step's build group for the
/// step runner, [`print_build_groups`]: it belongs to no tier.
fn groups_recipe(
    name: &str,
    recipe: &dump::Recipe,
    attributes: &dump::Attributes,
    source: &str,
) -> Result<(), RecipeError> {
    let what = format!("recipe `verify::{name}`");
    recipe.check_plain(&what)?;
    if let Some(key) = attributes.metadata.keys().find(|key| *key != "groups") {
        return Err(RecipeError::ExtraGroupsMetadata {
            recipe: what,
            key: key.clone(),
        });
    }
    if source != "build" {
        return Err(RecipeError::UnknownGroupsSource {
            recipe: what,
            source: source.to_owned(),
        });
    }
    if let Some(tier) = attributes.groups.first() {
        return Err(RecipeError::GroupsRecipeHasTier {
            recipe: what,
            tier: tier.clone(),
        });
    }
    let expected = "@cargo run --quiet -p acacia-dev-catalog --locked -- build-groups";
    if recipe.lines(&what)? != [expected] {
        return Err(RecipeError::UnexpectedGroupsCommand { recipe: what, expected });
    }
    Ok(())
}

fn row_step(row: &Row) -> CatalogStep {
    let mut env = row
        .env
        .iter()
        .map(|&(key, value)| (key.to_owned(), EnvValue::Literal(value.to_owned())))
        .collect::<BTreeMap<_, _>>();
    env.extend(
        row.workspace_env
            .iter()
            .map(|&(key, path)| (key.to_owned(), EnvValue::Workspace(path.to_owned()))),
    );
    CatalogStep {
        id: row.id.to_owned(),
        needs: row.needs().into_iter().map(str::to_owned).collect(),
        tiers: row.tiers.iter().map(|tier| (*tier).to_owned()).collect(),
        host: row.host.name().to_owned(),
        probes: row.probe().into_iter().map(str::to_owned).collect(),
        resources: row.resources().iter().map(|name| (*name).to_owned()).collect(),
        kind: row.runner_kind().map(str::to_owned),
        packages: Vec::new(),
        play_packages: Vec::new(),
        profile_full: false,
        rewritten: false,
        left_out_reason: None,
        env,
        unset: Vec::new(),
        command: body::unwrap_feature_check(&row.command())
            .iter()
            .map(|word| (*word).to_owned())
            .collect(),
        lines: vec![row.command().iter().map(|word| (*word).to_owned()).collect()],
        dependencies: row.waits.iter().map(|id| (*id).to_owned()).collect(),
    }
}

#[cfg(test)]
#[path = "tests/step_catalog/mod.rs"]
pub mod tests;
