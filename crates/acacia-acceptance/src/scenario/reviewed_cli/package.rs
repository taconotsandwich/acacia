use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use acacia_pkg::lockfile::Lockfile;

use super::{
    CliOutput,
    artifact::PlatformFileArtifact,
    inventory::capture_tree,
    local_registry::LocalRegistry,
    package_cache_oracle::{
        CacheRepositoryProjection, inspect_cache_repositories_at_boundary, require_cache_boundary_absent,
        reviewed_cache_repositories,
    },
    package_cli_checkout::{CheckoutIdentity, inspect_checkouts, reviewed_checkout_identities},
    package_cli_environment::ChildEnvironment,
    package_cli_registry::{seed_production_registry, validate_production_registry},
    package_model::{
        ObservedLockfile, ReviewedLockfile, cache_graph, read_lockfile, reviewed_diamond_lockfile,
        write_project_manifest,
    },
    package_oracle::{ProjectTreeSnapshot, capture_project_tree, validate_no_publication, validate_publication_delta},
    run_cli,
};
use crate::{ScenarioScope, scenario::process_observation::path_entry_exists};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PackageCase {
    Diamond,
    Cycle,
}

impl PackageCase {
    const fn id(self) -> &'static str {
        match self {
            Self::Diamond => "diamond",
            Self::Cycle => "cycle",
        }
    }
}

#[derive(Debug)]
pub(super) struct PackagePreparation {
    registry: LocalRegistry,
    repository_root: PathBuf,
    registry_root: PathBuf,
    git_cache_root: PathBuf,
    repository_inventory: Vec<PlatformFileArtifact>,
    registry_inventory: ProjectTreeSnapshot,
    child_environment: ChildEnvironment,
}

#[derive(Debug)]
pub(super) struct PackageObservation {
    case: PackageCase,
    output: CliOutput,
    before_project: ProjectTreeSnapshot,
    after_project: ProjectTreeSnapshot,
    publication: Result<BTreeSet<String>, String>,
    observed_lockfile: Result<Option<ObservedLockfile>, String>,
    reviewed_lockfile: Option<ReviewedLockfile>,
    checkouts: Result<BTreeMap<String, CheckoutIdentity>, String>,
    cache_repositories: Result<Vec<CacheRepositoryProjection>, String>,
    reviewed_cache_repositories: Vec<CacheRepositoryProjection>,
    integrity_failures: Vec<String>,
    build_artifact_count: u64,
}

pub(super) fn prepare(scope: &ScenarioScope, case: PackageCase) -> Result<PackagePreparation, String> {
    let (workspace_root, scenario_root) = scope
        .workspace_paths()
        .ok_or_else(|| "package preparation requires an installed workspace".to_owned())?;
    let registry_path = workspace_root.join("registry.json");
    let mut registry = LocalRegistry::load(&registry_path)?;
    let repository_root = registry.materialize_repositories(workspace_root)?;
    write_project_manifest(workspace_root, case == PackageCase::Diamond)?;
    let child_environment = ChildEnvironment::create(scenario_root)?;
    let registry_root = child_environment.registry_root();
    seed_production_registry(&registry, &registry_root)?;
    validate_production_registry(&registry_root)?;
    let git_cache_root = child_environment.git_cache_root();
    require_cache_boundary_absent(scenario_root, &git_cache_root)?;
    let repository_inventory = capture_tree(workspace_root, &repository_root)?;
    let registry_inventory = capture_project_tree(&registry_root)?;
    Ok(PackagePreparation {
        registry,
        repository_root,
        registry_root,
        git_cache_root,
        repository_inventory,
        registry_inventory,
        child_environment,
    })
}

pub(super) fn execute(
    scope: &mut ScenarioScope,
    case: PackageCase,
    preparation: &mut PackagePreparation,
) -> Result<PackageObservation, String> {
    let (workspace_root, scenario_root) = scope
        .workspace_paths()
        .ok_or_else(|| "package execution requires an installed workspace".to_owned())?;
    let workspace_root = workspace_root.to_owned();
    let scenario_root = scenario_root.to_owned();
    let before_project = capture_project_tree(&workspace_root)?;

    let mut command = scope.cli_process()?.command()?;
    command.arg("pkg").arg("install").arg("--project").arg(&workspace_root);
    preparation.child_environment.apply(&mut command);
    let output = run_cli(
        scope,
        &format!("package-cli-{}", case.id()),
        &format!("package CLI {}", case.id()),
        command,
    )?;

    let after_project = capture_project_tree(&workspace_root)?;
    let publication = match case {
        PackageCase::Diamond => validate_publication_delta(
            &before_project,
            &after_project,
            &[acacia_paths::PROJECT_MACHINE_LOCAL_DIR, "packages.lock"],
        ),
        PackageCase::Cycle => validate_no_publication(
            &before_project,
            &after_project,
            &[acacia_paths::PROJECT_MACHINE_LOCAL_DIR, "packages.lock"],
        ),
    };
    let reviewed_lockfile = match case {
        PackageCase::Diamond => Some(reviewed_diamond_lockfile(&workspace_root)?),
        PackageCase::Cycle => None,
    };
    let empty_lockfile = Lockfile::new();
    let reviewed_checkout_lock = reviewed_lockfile
        .as_ref()
        .map_or(&empty_lockfile, |reviewed| &reviewed.semantic);
    let checkouts = inspect_checkouts(&workspace_root, reviewed_checkout_lock);
    let reviewed_cache_graph = reviewed_lockfile
        .as_ref()
        .map_or_else(Vec::new, |reviewed| cache_graph(&reviewed.semantic));
    let reviewed_cache_repositories = match case {
        PackageCase::Diamond => reviewed_cache_repositories(&workspace_root, &reviewed_cache_graph)?,
        PackageCase::Cycle => Vec::new(),
    };
    let cache_repositories = match case {
        PackageCase::Diamond => inspect_cache_repositories_at_boundary(
            &scenario_root,
            &workspace_root,
            &preparation.git_cache_root,
            &reviewed_cache_graph,
        ),
        PackageCase::Cycle => {
            require_cache_boundary_absent(&scenario_root, &preparation.git_cache_root).map(|()| Vec::new())
        }
    };
    let observed_lockfile = read_lockfile(&workspace_root);
    let integrity_failures = preparation.validate(&workspace_root);
    let build_artifact_count = u64::from(path_entry_exists(&workspace_root.join("builds"))?);

    Ok(PackageObservation {
        case,
        output,
        before_project,
        after_project,
        publication,
        observed_lockfile,
        reviewed_lockfile,
        checkouts,
        cache_repositories,
        reviewed_cache_repositories,
        integrity_failures,
        build_artifact_count,
    })
}

impl PackagePreparation {
    fn validate(&self, workspace_root: &Path) -> Vec<String> {
        let mut failures = Vec::new();
        if let Err(error) = self.registry.verify_repositories_unchanged() {
            failures.push(error);
        }
        match capture_tree(workspace_root, &self.repository_root) {
            Ok(observed) if observed == self.repository_inventory => {}
            Ok(observed) => failures.push(format!(
                "materialized local repositories changed: expected {:#?}; observed {observed:#?}",
                self.repository_inventory
            )),
            Err(error) => failures.push(format!("inspect materialized local repositories: {error}")),
        }
        match capture_project_tree(&self.registry_root) {
            Ok(observed) if observed == self.registry_inventory => {}
            Ok(observed) => failures.push(format!(
                "production registry changed: expected {:#?}; observed {observed:#?}",
                self.registry_inventory
            )),
            Err(error) => failures.push(format!("inspect production registry: {error}")),
        }
        if let Err(error) = self.child_environment.validate() {
            failures.push(error);
        }
        failures
    }
}

impl PackageObservation {
    pub(super) fn verify_diamond_shared_release(&self) -> Result<(), String> {
        self.require_case(PackageCase::Diamond)?;
        let count = self
            .observed_lockfile
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .map_or(0, |lockfile| {
                lockfile
                    .semantic
                    .packages
                    .iter()
                    .filter(|package| package.name == "c11-shared")
                    .count() as u64
            });
        if count != 1 {
            return Err(format!("shared-release.count was {count}; expected 1"));
        }
        Ok(())
    }

    pub(super) fn verify_diamond_graph(&self) -> Result<(), String> {
        self.require_case(PackageCase::Diamond)?;
        let reviewed = self
            .reviewed_lockfile
            .as_ref()
            .ok_or_else(|| "reviewed diamond lockfile is absent".to_owned())?;
        let graph_matches = self
            .observed_lockfile
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .is_some_and(|observed| observed.semantic == reviewed.semantic)
            && self.publication.as_ref().is_ok_and(|roots| {
                roots
                    == &BTreeSet::from([
                        acacia_paths::PROJECT_MACHINE_LOCAL_DIR.to_owned(),
                        "packages.lock".to_owned(),
                    ])
            })
            && self.output.exit_code == Some(0)
            && self.output.stdout.valid_utf8
            && self.output.stdout.text.is_empty()
            && self.integrity_failures.is_empty();
        if !graph_matches {
            return Err(self.graph_actual());
        }
        let lock_matches = self
            .observed_lockfile
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .is_some_and(|observed| observed.bytes == reviewed.bytes && observed.semantic == reviewed.semantic);
        if !lock_matches {
            return Err(self.lock_actual());
        }
        Ok(())
    }

    pub(super) fn verify_diamond_storage(&self) -> Result<(), String> {
        self.require_case(PackageCase::Diamond)?;
        let reviewed = self
            .reviewed_lockfile
            .as_ref()
            .ok_or_else(|| "reviewed diamond lockfile is absent".to_owned())?;
        let cache_matches = self
            .cache_repositories
            .as_ref()
            .is_ok_and(|observed| observed == &self.reviewed_cache_repositories)
            && self.integrity_failures.is_empty();
        if !cache_matches {
            return Err(format!(
                "owned-cache observed={:?}; reviewed={:?}; integrity={:?}",
                self.cache_repositories, self.reviewed_cache_repositories, self.integrity_failures
            ));
        }
        let checkout_matches = self
            .checkouts
            .as_ref()
            .is_ok_and(|observed| observed == &reviewed_checkout_identities(&reviewed.semantic));
        if !checkout_matches {
            return Err(format!("readonly-checkout observed={:?}", self.checkouts));
        }
        Ok(())
    }

    pub(super) fn verify_cycle_error(&self) -> Result<(), String> {
        self.require_case(PackageCase::Cycle)?;
        let expected = "error: circular dependency detected: c11-cycle-a -> c11-cycle-b -> c11-cycle-a\n";
        let matches = self.output.exit_code == Some(1)
            && self.output.stdout.valid_utf8
            && self.output.stdout.text.is_empty()
            && self.output.stderr.valid_utf8
            && self.output.stderr.text == expected;
        if !matches {
            return Err(format!(
                "exit={:?}; stdout-utf8={}; stdout={:?}; stderr-utf8={}; stderr={:?}",
                self.output.exit_code,
                self.output.stdout.valid_utf8,
                self.output.stdout.text,
                self.output.stderr.valid_utf8,
                self.output.stderr.text
            ));
        }
        Ok(())
    }

    pub(super) fn verify_cycle_publication(&self) -> Result<(), String> {
        self.require_case(PackageCase::Cycle)?;
        let lock_count = self
            .observed_lockfile
            .as_ref()
            .map_or(1, |lockfile| u64::from(lockfile.is_some()));
        let cache_count = self
            .cache_repositories
            .as_ref()
            .map_or(1, |repositories| repositories.len() as u64);
        let checkout_count = self.checkouts.as_ref().map_or(1, |checkouts| checkouts.len() as u64);
        for (name, count) in [
            ("published lockfile", lock_count),
            ("published cache", cache_count),
            ("published checkout", checkout_count),
            ("published build artifact", self.build_artifact_count),
        ] {
            if count != 0 {
                return Err(format!("cycle rejection left {count} {name}(s)"));
            }
        }
        Ok(())
    }

    pub(super) fn verify_cycle_inventories(&self) -> Result<(), String> {
        self.require_case(PackageCase::Cycle)?;
        let project_matches =
            self.before_project == self.after_project && self.publication.as_ref().is_ok_and(BTreeSet::is_empty);
        if !project_matches {
            return Err(format!(
                "before={:?}; after={:?}; publication={:?}",
                self.before_project, self.after_project, self.publication
            ));
        }
        if !self.integrity_failures.is_empty() {
            return Err(format!("integrity failures={:?}", self.integrity_failures));
        }
        Ok(())
    }

    fn require_case(&self, expected: PackageCase) -> Result<(), String> {
        if self.case == expected {
            Ok(())
        } else {
            Err(format!(
                "reviewed package assertion expected {expected:?}, observed {:?}",
                self.case
            ))
        }
    }

    fn graph_actual(&self) -> String {
        format!(
            "exit={:?}; stdout={:?}; publication={:?}; lock={:?}; integrity={:?}",
            self.output.exit_code,
            self.output.stdout.text,
            self.publication,
            self.observed_lockfile,
            self.integrity_failures
        )
    }

    fn lock_actual(&self) -> String {
        format!(
            "observed={:?}; reviewed={:?}",
            self.observed_lockfile, self.reviewed_lockfile
        )
    }
}
