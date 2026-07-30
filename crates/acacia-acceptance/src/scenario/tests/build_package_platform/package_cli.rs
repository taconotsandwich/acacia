use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

use acacia_pkg::lockfile::{Lockfile, LockfileEntry};
use semver::Version;

use super::super::executable_artifacts::{
    ExecutableRole, HostedExecutableArtifact, RequiredExecutableArtifact,
};
use super::{
    artifact::PlatformFileArtifact,
    inventory::capture_tree,
    local_registry::LocalRegistry,
    package_cache_oracle::{
        inspect_cache_repositories_at_boundary, require_cache_boundary_absent,
        reviewed_cache_repositories, CacheRepositoryProjection,
    },
    package_cli_checkout::{inspect_checkouts, reviewed_checkout_identities, CheckoutIdentity},
    package_cli_environment::ChildEnvironment,
    package_cli_registry::{seed_production_registry, validate_production_registry},
    package_oracle::{
        capture_project_tree, render_reviewed_lock, validate_no_publication,
        validate_publication_delta, ProjectTreeSnapshot, ReviewedLockEntry,
    },
    packages::ResolvedProjection,
    process::{
        drain_worker_processes, path_entry_exists, read_bounded_regular_file, wait_for_worker_exit,
    },
};
use crate::{
    bounded_process::{display_output, BoundedPipeCapture},
    identify_fixture_source,
    scenario::{prepare_command_environment, set_controlled_command_path},
    FixtureIdentity, FixtureSourceKind, FixtureWorkspace, ScenarioProcessRegistry,
};

const CLI_TIMEOUT: Duration = Duration::from_secs(60);
const LOCKFILE_LIMIT: u64 = 1024 * 1024;

#[derive(Clone, Copy)]
enum PackageCliCase {
    Diamond,
    Cycle,
}

impl PackageCliCase {
    const fn id(self) -> &'static str {
        match self {
            Self::Diamond => "diamond",
            Self::Cycle => "cycle",
        }
    }
}

#[derive(Debug)]
struct PackageCliObservation {
    exit_code: Option<i32>,
    stdout: String,
    stderr: String,
    before_project: ProjectTreeSnapshot,
    after_project: ProjectTreeSnapshot,
    publication: Result<BTreeSet<String>, String>,
    lockfile: Option<ObservedLockfile>,
    reviewed_lockfile: Option<ReviewedLockfile>,
    checkouts: Result<BTreeMap<String, CheckoutIdentity>, String>,
    cache_repositories: Result<Vec<CacheRepositoryProjection>, String>,
    reviewed_cache_repositories: Vec<CacheRepositoryProjection>,
}

#[derive(Debug)]
struct ObservedLockfile {
    bytes: String,
    semantic: Lockfile,
}

#[derive(Debug)]
struct ReviewedLockfile {
    bytes: String,
    semantic: Lockfile,
}

#[test]
fn exact_cli_registry_diamond_publishes_reviewed_lock_and_checkouts() {
    let execution = execute(PackageCliCase::Diamond);
    let observation =
        execution.expect("exact package CLI diamond execution and teardown must complete");

    assert_eq!(
        observation.exit_code,
        Some(0),
        "exact CLI registry resolution failed instead of publishing the reviewed graph:\n{}",
        observation.stderr
    );
    assert!(
        observation.stdout.is_empty(),
        "package install unexpectedly wrote stdout: {:?}",
        observation.stdout
    );
    assert_eq!(
        observation
            .publication
            .expect("diamond publication must change only reviewed output roots"),
        BTreeSet::from([".acacia-packages".to_owned(), "packages.lock".to_owned()])
    );
    let observed = observation
        .lockfile
        .as_ref()
        .expect("diamond execution must publish packages.lock");
    let reviewed = observation
        .reviewed_lockfile
        .as_ref()
        .expect("diamond execution must retain the reviewed lockfile");
    assert_eq!(
        observed.bytes, reviewed.bytes,
        "exact CLI packages.lock bytes differ from the independently rendered reviewed lock"
    );
    assert_eq!(
        observed.semantic, reviewed.semantic,
        "exact CLI packages.lock differs from the reviewed registry graph"
    );
    assert_eq!(
        observation
            .checkouts
            .expect("exact CLI checkouts must be structurally inspectable"),
        reviewed_checkout_identities(&reviewed.semantic),
        "exact CLI checkouts differ from the reviewed registry graph"
    );
    assert_eq!(
        observation
            .cache_repositories
            .expect("exact CLI Git cache must be structurally inspectable"),
        observation.reviewed_cache_repositories,
        "exact CLI Git cache differs from the reviewed directories, origins, tags, commits, and HEADs"
    );
}

#[test]
fn exact_cli_registry_cycle_reports_closed_path_without_project_publication() {
    let execution = execute(PackageCliCase::Cycle);
    let observation =
        execution.expect("exact package CLI cycle execution and teardown must complete");

    assert_eq!(observation.exit_code, Some(1));
    assert!(
        observation.stdout.is_empty(),
        "package cycle unexpectedly wrote stdout: {:?}",
        observation.stdout
    );
    assert_eq!(
        observation.before_project, observation.after_project,
        "cycle rejection changed the isolated project"
    );
    assert!(
        observation
            .publication
            .expect("cycle publication delta must be inspectable")
            .is_empty(),
        "cycle rejection published project paths"
    );
    assert!(observation.lockfile.is_none());
    assert!(observation.reviewed_lockfile.is_none());
    assert!(observation
        .checkouts
        .expect("cycle checkout absence must be structurally inspectable")
        .is_empty());
    assert!(observation.reviewed_cache_repositories.is_empty());
    assert!(observation
        .cache_repositories
        .expect("cycle rejection must not publish the scenario-owned Git cache boundary")
        .is_empty());
    assert_eq!(
        observation.stderr,
        "error: circular dependency detected: c11-cycle-a -> c11-cycle-b -> c11-cycle-a\n",
        "the exact CLI must preserve the reviewed typed closed cycle"
    );
}

fn execute(case: PackageCliCase) -> Result<PackageCliObservation, String> {
    let mut scenario = PackageCliScenario::new(case)?;
    let run = scenario.run(case);
    let finish = scenario.finish();
    match (run, finish) {
        (Ok(observation), Ok(())) => Ok(observation),
        (Err(error), Ok(())) => Err(error),
        (Ok(_), Err(finish_error)) => Err(finish_error),
        (Err(error), Err(finish_error)) => Err(format!(
            "{error}; package CLI teardown also failed: {finish_error}"
        )),
    }
}

struct PackageCliScenario {
    identity: FixtureIdentity,
    workspace: Option<FixtureWorkspace>,
    executable: RequiredExecutableArtifact,
    hosted_executable: HostedExecutableArtifact,
    registry: LocalRegistry,
    repository_root: PathBuf,
    registry_root: PathBuf,
    git_cache_root: PathBuf,
    repository_inventory: Vec<PlatformFileArtifact>,
    registry_inventory: ProjectTreeSnapshot,
    child_environment: ChildEnvironment,
    processes: ScenarioProcessRegistry,
    finished: bool,
}

impl PackageCliScenario {
    fn new(case: PackageCliCase) -> Result<Self, String> {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let identity = identify_fixture_source(
            "c11_package_registry",
            FixtureSourceKind::Local,
            &manifest_dir.join("tests/fixtures"),
            &manifest_dir.join("../../samples"),
        )
        .map_err(|error| format!("capture package CLI fixture identity: {error}"))?;
        let workspace = FixtureWorkspace::copy_from_identity(&identity)
            .map_err(|error| format!("copy package CLI fixture: {error}"))?;
        let executable = RequiredExecutableArtifact::from_environment(ExecutableRole::AcaciaCli)
            .map_err(|error| format!("bind exact acacia package CLI: {error}"))?;
        let hosted_executable = executable
            .copy_into(workspace.scenario_root())
            .map_err(|error| format!("host exact acacia package CLI: {error}"))?;
        let registry_path = workspace.working_root().join("registry.json");
        let mut registry = LocalRegistry::load(&registry_path)?;
        let repository_root = registry.materialize_repositories(workspace.working_root())?;
        write_project_manifest(workspace.working_root(), case)?;
        let child_environment = ChildEnvironment::create(workspace.scenario_root())?;
        let registry_root = child_environment.registry_root();
        seed_production_registry(&registry, &registry_root)?;
        validate_production_registry(&registry_root)?;
        let git_cache_root = child_environment.git_cache_root();
        require_cache_boundary_absent(workspace.scenario_root(), &git_cache_root)?;
        let repository_inventory = capture_tree(workspace.working_root(), &repository_root)?;
        let registry_inventory = capture_project_tree(&registry_root)?;

        Ok(Self {
            identity,
            workspace: Some(workspace),
            executable,
            hosted_executable,
            registry,
            repository_root,
            registry_root,
            git_cache_root,
            repository_inventory,
            registry_inventory,
            child_environment,
            processes: ScenarioProcessRegistry::default(),
            finished: false,
        })
    }

    fn run(&mut self, case: PackageCliCase) -> Result<PackageCliObservation, String> {
        let workspace = self
            .workspace
            .as_ref()
            .ok_or_else(|| "package CLI workspace was already removed".to_owned())?;
        let before_project = capture_project_tree(workspace.working_root())?;

        let mut command = Command::new(self.hosted_executable.canonical_path());
        prepare_command_environment(&mut command, workspace.working_root())?;
        set_controlled_command_path(&mut command, &[])?;
        command
            .arg("pkg")
            .arg("install")
            .arg("--project")
            .arg(workspace.working_root())
            .stdin(Stdio::null());
        self.child_environment.apply(&mut command);
        BoundedPipeCapture::configure(&mut command);
        let process = self
            .processes
            .spawn(format!("package-cli-{}", case.id()), &mut command)?;
        let stdout = self
            .processes
            .take_stdout(process)?
            .ok_or_else(|| "package CLI stdout pipe was not available".to_owned())?;
        let stderr = self
            .processes
            .take_stderr(process)?
            .ok_or_else(|| "package CLI stderr pipe was not available".to_owned())?;
        let description = format!("package CLI {}", case.id());
        let mut capture = BoundedPipeCapture::from_pipes(stdout, stderr, &description)?;
        let wait = wait_for_worker_exit(
            &mut self.processes,
            process,
            &mut capture,
            &description,
            CLI_TIMEOUT,
        );
        let drain = drain_worker_processes(&mut self.processes);
        let output = capture.finish(&description);
        let mut failures = output.issues;
        if let Err(error) = &wait {
            failures.push(error.clone());
        }
        if let Err(error) = drain {
            failures.push(error);
        }
        if !failures.is_empty() {
            return Err(format!(
                "{}; stdout: {}; stderr: {}",
                failures.join("; "),
                display_output(&output.stdout),
                display_output(&output.stderr)
            ));
        }
        let status = wait.expect("successful wait must retain package CLI status");

        let after_project = capture_project_tree(workspace.working_root())?;
        let publication = match case {
            PackageCliCase::Diamond => validate_publication_delta(
                &before_project,
                &after_project,
                &[".acacia-packages", "packages.lock"],
            ),
            PackageCliCase::Cycle => validate_no_publication(
                &before_project,
                &after_project,
                &[".acacia-packages", "packages.lock"],
            ),
        };
        let reviewed_lockfile = match case {
            PackageCliCase::Diamond => Some(reviewed_diamond_lockfile(workspace.working_root())?),
            PackageCliCase::Cycle => None,
        };
        let empty_lockfile = Lockfile::new();
        let reviewed_checkout_lock = reviewed_lockfile
            .as_ref()
            .map_or(&empty_lockfile, |reviewed| &reviewed.semantic);
        let checkouts = inspect_checkouts(workspace.working_root(), reviewed_checkout_lock);
        let reviewed_cache_graph = reviewed_lockfile
            .as_ref()
            .map_or_else(Vec::new, |reviewed| cache_graph(&reviewed.semantic));
        let reviewed_cache_repositories = match case {
            PackageCliCase::Diamond => {
                reviewed_cache_repositories(workspace.working_root(), &reviewed_cache_graph)?
            }
            PackageCliCase::Cycle => Vec::new(),
        };
        let cache_repositories = match case {
            PackageCliCase::Diamond => inspect_cache_repositories_at_boundary(
                workspace.scenario_root(),
                workspace.working_root(),
                &self.git_cache_root,
                &reviewed_cache_graph,
            ),
            PackageCliCase::Cycle => {
                require_cache_boundary_absent(workspace.scenario_root(), &self.git_cache_root)
                    .map(|()| Vec::new())
            }
        };
        self.executable
            .validate_unchanged()
            .map_err(|error| format!("package CLI executable changed: {error}"))?;
        self.hosted_executable
            .validate_unchanged(&self.executable)
            .map_err(|error| format!("hosted package CLI executable changed: {error}"))?;
        self.identity
            .validate_current_source()
            .map_err(|error| format!("package CLI fixture source changed: {error}"))?;
        self.child_environment.validate()?;
        Ok(PackageCliObservation {
            exit_code: status.code(),
            stdout: String::from_utf8(output.stdout)
                .map_err(|_| "package CLI stdout was not UTF-8".to_owned())?,
            stderr: String::from_utf8(output.stderr)
                .map_err(|_| "package CLI stderr was not UTF-8".to_owned())?,
            before_project,
            after_project,
            publication,
            lockfile: read_lockfile(workspace.working_root())?,
            reviewed_lockfile,
            checkouts,
            cache_repositories,
            reviewed_cache_repositories,
        })
    }

    fn finish(mut self) -> Result<(), String> {
        let mut violations = Vec::new();
        let terminate = self.processes.terminate_all();
        violations.extend(
            terminate
                .failures
                .into_iter()
                .map(|failure| format!("terminate {}: {}", failure.resource, failure.message)),
        );
        let reap = self.processes.reap_all();
        violations.extend(
            reap.failures
                .into_iter()
                .map(|failure| format!("reap {}: {}", failure.resource, failure.message)),
        );
        if !self.processes.all_reaped() {
            violations.push("package CLI process tree was not fully reaped".to_owned());
        }
        if let Err(error) = self.executable.validate_unchanged() {
            violations.push(format!("package CLI executable changed: {error}"));
        }
        if let Err(error) = self.hosted_executable.validate_unchanged(&self.executable) {
            violations.push(format!("hosted package CLI executable changed: {error}"));
        }
        if let Err(error) = self.child_environment.validate() {
            violations.push(error);
        }
        if let Err(error) = self.registry.verify_repositories_unchanged() {
            violations.push(error);
        }
        if let Some(workspace) = self.workspace.as_ref() {
            compare_inventory(
                "materialized local repositories",
                &self.repository_inventory,
                capture_tree(workspace.working_root(), &self.repository_root),
                &mut violations,
            );
            compare_project_tree(
                "production registry v1",
                &self.registry_inventory,
                capture_project_tree(&self.registry_root),
                &mut violations,
            );
        }

        let can_remove = self.processes.all_reaped();
        if let Some(workspace) = self.workspace.take() {
            let scenario_root = workspace.scenario_root().to_owned();
            if can_remove {
                if let Err(error) = workspace.remove() {
                    violations.push(format!("remove package CLI workspace: {error}"));
                } else if scenario_root.exists() {
                    violations.push(format!(
                        "package CLI scenario root remains at {}",
                        scenario_root.display()
                    ));
                }
            } else {
                std::mem::forget(workspace);
            }
        }
        if let Err(error) = self.identity.validate_current_source() {
            violations.push(format!("package CLI fixture source changed: {error}"));
        }
        self.finished = true;
        if violations.is_empty() {
            Ok(())
        } else {
            Err(violations.join("; "))
        }
    }
}

impl Drop for PackageCliScenario {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let reaped = self.processes.emergency_cleanup();
        if let Some(workspace) = self.workspace.take() {
            if reaped {
                let _ = workspace.remove();
            } else {
                std::mem::forget(workspace);
            }
        }
    }
}

fn write_project_manifest(root: &Path, case: PackageCliCase) -> Result<(), String> {
    let packages = match case {
        PackageCliCase::Diamond => {
            "c11-alpha = { registry = true, version = \"=1.0.0\" }\n\
             c11-beta = { registry = true, version = \"=1.0.0\" }\n"
        }
        PackageCliCase::Cycle => "c11-cycle-a = { registry = true, version = \"=1.0.0\" }\n",
    };
    fs::write(
        root.join("acacia.toml"),
        format!(
            "[project]\nname = \"C11PackageCliProbe\"\nversion = \"0.1.0\"\n\n\
             [engine]\nversion = \"0.1.0\"\n\n\
             [engine.packages]\nenabled = []\n\n\
             [packages]\n{packages}"
        ),
    )
    .map_err(|error| format!("write package CLI project manifest: {error}"))
}

fn read_lockfile(root: &Path) -> Result<Option<ObservedLockfile>, String> {
    let path = root.join("packages.lock");
    if !path_entry_exists(&path)? {
        return Ok(None);
    }
    let bytes = read_bounded_regular_file(&path, LOCKFILE_LIMIT, "CLI packages.lock")?;
    let bytes =
        String::from_utf8(bytes).map_err(|_| "CLI packages.lock is not exact UTF-8".to_owned())?;
    let semantic =
        Lockfile::from_toml(&bytes).map_err(|error| format!("parse CLI packages.lock: {error}"))?;
    Ok(Some(ObservedLockfile { bytes, semantic }))
}

fn reviewed_diamond_lockfile(root: &Path) -> Result<ReviewedLockfile, String> {
    let mut semantic = Lockfile::new();
    let mut reviewed_entries = Vec::new();
    for (name, version, commit, dependencies) in [
        (
            "c11-alpha",
            Version::new(1, 0, 0),
            "10a8f448d4f52569c4296f8fdef9363d6d8617af",
            vec!["c11-shared".to_owned()],
        ),
        (
            "c11-beta",
            Version::new(1, 0, 0),
            "1b02a47f8466f41337c168598a5a422f2d47ca1d",
            vec!["c11-shared".to_owned()],
        ),
        (
            "c11-shared",
            Version::new(2, 4, 0),
            "02a61af50db5829c9e2ef605e0ccf8f48bcef29d",
            Vec::new(),
        ),
    ] {
        let repository = root.join(".c11-local-registry").join(name);
        let repository = repository.to_str().ok_or_else(|| {
            format!(
                "reviewed local registry path is not UTF-8: {}",
                repository.display()
            )
        })?;
        let reviewed = ReviewedLockEntry {
            name: name.to_owned(),
            version: version.to_string(),
            source: format!("git+{repository}?tag=v{version}"),
            commit: commit.to_owned(),
            dependencies,
        };
        semantic.packages.push(LockfileEntry {
            name: reviewed.name.clone(),
            version: reviewed.version.clone(),
            source: reviewed.source.clone(),
            commit: reviewed.commit.clone(),
            dependencies: reviewed.dependencies.clone(),
        });
        reviewed_entries.push(reviewed);
    }
    Ok(ReviewedLockfile {
        bytes: render_reviewed_lock(&reviewed_entries)?,
        semantic,
    })
}

fn cache_graph(lockfile: &Lockfile) -> Vec<ResolvedProjection> {
    lockfile
        .packages
        .iter()
        .map(|entry| ResolvedProjection {
            name: entry.name.clone(),
            version: entry.version.clone(),
            commit: entry.commit.clone(),
            source: entry.source.clone(),
            dependencies: entry.dependencies.clone(),
        })
        .collect()
}

fn compare_inventory(
    label: &str,
    expected: &[PlatformFileArtifact],
    observed: Result<Vec<PlatformFileArtifact>, String>,
    violations: &mut Vec<String>,
) {
    match observed {
        Ok(observed) if observed == expected => {}
        Ok(observed) => violations.push(format!(
            "{label} changed:\nexpected {expected:#?}\nobserved {observed:#?}"
        )),
        Err(error) => violations.push(format!("inspect {label}: {error}")),
    }
}

fn compare_project_tree(
    label: &str,
    expected: &ProjectTreeSnapshot,
    observed: Result<ProjectTreeSnapshot, String>,
    violations: &mut Vec<String>,
) {
    match observed {
        Ok(observed) if &observed == expected => {}
        Ok(observed) => violations.push(format!(
            "{label} changed:\nexpected {expected:#?}\nobserved {observed:#?}"
        )),
        Err(error) => violations.push(format!("inspect {label}: {error}")),
    }
}
