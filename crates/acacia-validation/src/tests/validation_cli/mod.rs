use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

use acacia_validation::{
    CatalogCompleteness, CompletenessInventory, CoverageMapping, EvidenceArtifact, EvidenceBundle,
    EvidenceDefinitionId, EvidenceDigest, EvidenceMapping, EvidenceRegistration, EvidenceSubject,
    GitCommit, NamedDigest, Oracle, OracleClass, OracleId, OracleIndependence, OracleStrength,
    RepositoryState, RequiredEvidence, Requirement, RequirementCriticality, RequirementId,
    RequirementInventory, RunIdentity, RunProvenance, RunProvenanceInput, SourceAuthority,
    SourceDisposition, SourceProvenance, SourceUse, TargetCardinality, ToolVersion,
    ValidationCatalog, ValidationOutcome, VerificationBoundary, WorkspaceSubject,
};
use serde_json::{Value, json};

use super::run;

mod argument_parsing_tests;
mod catalog_binding_tests;

static FIXTURE_COUNTER: AtomicU64 = AtomicU64::new(0);

#[test]
fn check_structure_reports_gate_and_catalog_completeness_separately() {
    let fixture = FixtureDirectory::new();
    let catalog = catalog();
    let catalog_path = fixture.write("catalog.json", &catalog.encode_json().unwrap());
    let inventory_path = fixture.write(
        "inventory.json",
        &completeness_inventory(&catalog).encode_json().unwrap(),
    );

    let result = invoke(vec![
        "check-structure".to_owned(),
        "--inventory".to_owned(),
        path_arg(&inventory_path),
        path_arg(&catalog_path),
    ]);
    assert_eq!(result.code, 1);
    assert!(result.stderr.is_none());
    assert_eq!(result.stdout["command"], "check-structure");
    assert_eq!(result.stdout["gatePassed"], false);
    assert_eq!(result.stdout["complete"], false);
    assert_eq!(result.stdout["reportOnly"], false);
    assert_eq!(
        result.stdout["details"]["findings"][0]["kind"],
        "catalog-declares-partial-coverage"
    );
}

#[test]
fn check_structure_runs_the_ratchet_over_the_explicit_inventory() {
    let fixture = FixtureDirectory::new();
    let catalog = complete_catalog();
    let catalog_path = fixture.write("catalog.json", &catalog.encode_json().unwrap());
    let inventory = completeness_inventory(&catalog);
    let inventory_path = fixture.write("inventory.json", &inventory.encode_json().unwrap());

    let complete = invoke(vec![
        "check-structure".to_owned(),
        "--inventory".to_owned(),
        path_arg(&inventory_path),
        path_arg(&catalog_path),
    ]);
    assert_eq!(complete.code, 0);
    assert_eq!(complete.stdout["gatePassed"], true);
    assert_eq!(complete.stdout["complete"], true);
    assert_eq!(complete.stdout["details"]["findings"], json!([]));
    assert_eq!(
        complete.stdout["details"]["inventoryDigest"],
        inventory.digest().unwrap().as_str()
    );
    assert_eq!(
        complete.stdout["details"]["inventoryProvenance"],
        json!({
            "artifact": path_arg(&inventory_path),
            "encoding": "canonical-json",
            "workspaceSubjectCount": inventory.workspace_subjects().len(),
            "coverageMappingCount": inventory.coverage().len(),
            "configurationCount": inventory.configurations().len(),
            "evidenceRegistrationCount": inventory.evidence().len(),
            "exclusionCount": inventory.exclusions().len(),
        })
    );

    let subject = WorkspaceSubject::crate_package("acacia-validation").unwrap();
    let substituted_id = EvidenceDefinitionId::parse("evidence.cli-hots").unwrap();
    let substituted = CompletenessInventory::new(
        catalog.digest().unwrap(),
        vec![subject.clone()],
        vec![CoverageMapping::new(subject, vec![substituted_id.clone()])],
        Vec::new(),
        vec![EvidenceRegistration::new(
            substituted_id,
            Some(requirement_id()),
        )],
        Vec::new(),
    );
    let substituted_path = fixture.write(
        "substituted-inventory.json",
        &substituted.encode_json().unwrap(),
    );
    let rejected = invoke(vec![
        "check-structure".to_owned(),
        "--inventory".to_owned(),
        path_arg(&substituted_path),
        path_arg(&catalog_path),
    ]);
    assert_eq!(rejected.code, 1);
    assert_eq!(rejected.stdout["gatePassed"], false);
    assert!(
        rejected.stdout["details"]["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|finding| finding["kind"] == "catalog-evidence-unregistered")
    );
}

#[test]
fn run_can_pass_known_evidence_without_claiming_complete_coverage() {
    let fixture = FixtureDirectory::new();
    let catalog = catalog();
    let catalog_path = fixture.write("catalog.json", &catalog.encode_json().unwrap());
    let inventory = completeness_inventory(&catalog);
    let inventory_path = fixture.write("inventory.json", &inventory.encode_json().unwrap());
    let bundle_path = fixture.write("bundle.json", &bundle(&catalog, false).encode_json());

    let result = invoke(vec![
        "run".to_owned(),
        "--scope".to_owned(),
        "host".to_owned(),
        "--inventory".to_owned(),
        path_arg(&inventory_path),
        path_arg(&catalog_path),
        path_arg(&bundle_path),
    ]);
    assert_eq!(result.code, 0);
    assert_eq!(result.stdout["gatePassed"], true);
    assert_eq!(result.stdout["complete"], false);
    assert_eq!(result.stdout["details"]["catalogOutcome"], "not-run");
    assert_eq!(
        result.stdout["details"]["inventoryDigest"],
        inventory.digest().unwrap().as_str()
    );
    assert_eq!(
        result.stdout["details"]["inventoryProvenance"]["artifact"],
        path_arg(&inventory_path)
    );
}

#[test]
fn run_does_not_erase_complete_coverage_when_evidence_fails() {
    let fixture = FixtureDirectory::new();
    let catalog = complete_catalog();
    let catalog_path = fixture.write("catalog.json", &catalog.encode_json().unwrap());
    let inventory_path = fixture.write(
        "inventory.json",
        &completeness_inventory(&catalog).encode_json().unwrap(),
    );
    let bundle_path = fixture.write(
        "bundle.json",
        &bundle_with_outcome(&catalog, false, ValidationOutcome::Failed).encode_json(),
    );

    let result = invoke(vec![
        "run".to_owned(),
        "--scope".to_owned(),
        "host".to_owned(),
        "--inventory".to_owned(),
        path_arg(&inventory_path),
        path_arg(&catalog_path),
        path_arg(&bundle_path),
    ]);
    assert_eq!(result.code, 1);
    assert_eq!(result.stdout["gatePassed"], false);
    assert_eq!(result.stdout["complete"], true);
    assert_eq!(result.stdout["details"]["catalogOutcome"], "failed");
}

#[test]
fn report_only_is_explicit_and_only_changes_a_gate_failure_exit_code() {
    let fixture = FixtureDirectory::new();
    let catalog = catalog();
    let catalog_path = fixture.write("catalog.json", &catalog.encode_json().unwrap());
    let inventory_path = fixture.write(
        "inventory.json",
        &completeness_inventory(&catalog).encode_json().unwrap(),
    );
    let bundle_path = fixture.write("bundle.json", &bundle(&catalog, false).encode_json());
    let base = vec![
        "run".to_owned(),
        "--scope".to_owned(),
        "different-host".to_owned(),
        "--inventory".to_owned(),
        path_arg(&inventory_path),
        path_arg(&catalog_path),
        path_arg(&bundle_path),
    ];

    let blocked = invoke(base.clone());
    assert_eq!(blocked.code, 1);
    assert_eq!(blocked.stdout["gatePassed"], false);
    assert_eq!(blocked.stdout["reportOnly"], false);

    let mut reporting = base;
    reporting.push("--report-only".to_owned());
    let reported = invoke(reporting);
    assert_eq!(reported.code, 0);
    assert_eq!(reported.stdout["gatePassed"], false);
    assert_eq!(reported.stdout["complete"], false);
    assert_eq!(reported.stdout["reportOnly"], true);
}

#[test]
fn merge_emits_a_bundle_set_without_claiming_requirement_completeness() {
    let fixture = FixtureDirectory::new();
    let catalog = catalog();
    let bundle_path = fixture.write("bundle.json", &bundle(&catalog, false).encode_json());

    let result = invoke(vec!["merge".to_owned(), path_arg(&bundle_path)]);
    assert_eq!(result.code, 0);
    assert_eq!(result.stdout["gatePassed"], true);
    assert_eq!(result.stdout["complete"], false);
    assert_eq!(result.stdout["details"]["mode"], "development");
    assert_eq!(result.stdout["details"]["bundleCount"], 1);
    assert!(result.stdout["details"]["bundleSet"].is_object());
}

#[test]
fn release_merge_rejects_dirty_evidence_unless_explicitly_report_only() {
    let fixture = FixtureDirectory::new();
    let catalog = catalog();
    let bundle_path = fixture.write("dirty.json", &bundle(&catalog, true).encode_json());
    let args = vec![
        "merge".to_owned(),
        path_arg(&bundle_path),
        "--mode".to_owned(),
        "release".to_owned(),
    ];

    let blocked = invoke(args.clone());
    assert_eq!(blocked.code, 1);
    assert_eq!(blocked.stdout["gatePassed"], false);
    assert_eq!(blocked.stdout["complete"], false);
    assert_eq!(blocked.stdout["details"]["mode"], "release");

    let mut reporting = args;
    reporting.push("--report-only".to_owned());
    let reported = invoke(reporting);
    assert_eq!(reported.code, 0);
    assert_eq!(reported.stdout["gatePassed"], false);
    assert_eq!(reported.stdout["reportOnly"], true);
}

#[test]
fn spec_diff_reports_changed_candidates_and_honors_report_only() {
    let repository = FixtureRepository::new();
    repository.write(
        "runtime.md",
        "# Runtime\n\nThe runtime advances one fixed step.\n",
    );
    let base = repository.commit("base specification");
    repository.write(
        "runtime.md",
        "# Runtime\n\nThe runtime advances two fixed steps.\n",
    );
    let args = vec![
        "spec-diff".to_owned(),
        "--repository".to_owned(),
        path_arg(repository.path()),
        "--from".to_owned(),
        base,
        "--worktree".to_owned(),
        path_arg(repository.path()),
    ];

    let blocked = invoke(args.clone());
    assert_eq!(blocked.code, 1);
    assert_eq!(blocked.stdout["gatePassed"], false);
    assert_eq!(blocked.stdout["complete"], false);
    assert_eq!(
        blocked.stdout["details"]["changed"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let mut reporting = args;
    reporting.push("--report-only".to_owned());
    let reported = invoke(reporting);
    assert_eq!(reported.code, 0);
    assert_eq!(reported.stdout["reportOnly"], true);
}

#[test]
fn spec_diff_does_not_treat_an_unrelated_commit_as_a_claim_change() {
    let repository = FixtureRepository::new();
    repository.write(
        "runtime.md",
        "# Runtime\n\nThe runtime advances one fixed step.\n",
    );
    let base = repository.commit("base specification");
    repository.write("notes.txt", "not a specification candidate\n");
    let target = repository.commit("unrelated change");

    let result = invoke(vec![
        "spec-diff".to_owned(),
        "--repository".to_owned(),
        path_arg(repository.path()),
        "--from".to_owned(),
        base,
        "--to".to_owned(),
        target,
    ]);
    assert_eq!(result.code, 0);
    assert_eq!(result.stdout["gatePassed"], true);
    assert_eq!(result.stdout["complete"], true);
    assert_ne!(
        result.stdout["details"]["baseDigest"],
        result.stdout["details"]["targetDigest"]
    );
}

#[test]
fn malformed_or_unknown_input_fails_even_in_report_only_mode() {
    let fixture = FixtureDirectory::new();
    let catalog = catalog();
    let inventory_path = fixture.write(
        "inventory.json",
        &completeness_inventory(&catalog).encode_json().unwrap(),
    );
    let mut encoded = serde_json::to_value(catalog).unwrap();
    encoded
        .as_object_mut()
        .unwrap()
        .insert("unknownField".to_owned(), json!(true));
    let path = fixture.write("unknown.json", &serde_json::to_string(&encoded).unwrap());

    let result = invoke(vec![
        "check-structure".to_owned(),
        "--inventory".to_owned(),
        path_arg(&inventory_path),
        path_arg(&path),
        "--report-only".to_owned(),
    ]);
    assert_eq!(result.code, 2);
    assert!(result.stdout.is_null());
    let error = result.stderr.unwrap();
    assert_eq!(error["gatePassed"], false);
    assert_eq!(error["complete"], false);
}

#[test]
fn unknown_subcommands_and_options_fail_closed() {
    let unknown_command = invoke(vec!["validation-v2".to_owned()]);
    assert_eq!(unknown_command.code, 2);
    assert!(unknown_command.stderr.is_some());

    let unknown_option = invoke(vec!["merge".to_owned(), "--accept-anything".to_owned()]);
    assert_eq!(unknown_option.code, 2);
    assert!(unknown_option.stderr.is_some());

    let consumed_option = invoke(vec![
        "run".to_owned(),
        "--scope".to_owned(),
        "--report-only".to_owned(),
        "catalog.json".to_owned(),
        "bundle.json".to_owned(),
    ]);
    assert_eq!(consumed_option.code, 2);
    assert!(consumed_option.stdout.is_null());
}

struct InvocationResult {
    code: i32,
    stdout: Value,
    stderr: Option<Value>,
}

fn invoke(args: Vec<String>) -> InvocationResult {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let code = run(
        args.into_iter().map(std::ffi::OsString::from),
        &mut stdout,
        &mut stderr,
    );
    InvocationResult {
        code,
        stdout: if stdout.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&stdout)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&stdout).into_owned()))
        },
        stderr: if stderr.is_empty() {
            None
        } else {
            Some(
                serde_json::from_slice(&stderr).unwrap_or_else(|_| {
                    Value::String(String::from_utf8_lossy(&stderr).into_owned())
                }),
            )
        },
    }
}

fn catalog() -> ValidationCatalog {
    ValidationCatalog {
        scope: "validation CLI fixture".to_owned(),
        completeness: CatalogCompleteness::Partial {
            rationale: "the fixture intentionally covers one host requirement".to_owned(),
            omitted_scopes: vec!["other product requirements".to_owned()],
        },
        requirements: vec![Requirement {
            id: requirement_id(),
            statement: "The host runtime follows the declared transition.".to_owned(),
            criticality: RequirementCriticality::Required,
            sources: vec![SourceProvenance {
                origin: "validation CLI tests".to_owned(),
                revision: "fixture".to_owned(),
                document: "runtime.md".to_owned(),
                locator: "runtime transition".to_owned(),
                authority: SourceAuthority::RepositoryContract,
                source_use: SourceUse::Normative,
                disposition: SourceDisposition::Accepted,
            }],
            oracles: vec![Oracle {
                id: oracle_id(),
                class: OracleClass::StateTransition,
                independence: OracleIndependence::IndependentlyDerived,
                strength: OracleStrength::Independent,
                boundary: VerificationBoundary::IndependentReference,
                description: "An independent host transition model.".to_owned(),
            }],
            evidence: vec![RequiredEvidence {
                id: evidence_id(),
                oracle_id: oracle_id(),
                environment: "host".to_owned(),
                required: true,
            }],
            negative_controls: Vec::new(),
        }],
    }
}

fn complete_catalog() -> ValidationCatalog {
    let mut catalog = catalog();
    catalog.completeness = CatalogCompleteness::Complete {
        inventory: RequirementInventory {
            provenance: catalog.requirements[0].sources[0].clone(),
            expected_requirement_ids: vec![requirement_id()],
        },
    };
    catalog
}

fn bundle(catalog: &ValidationCatalog, dirty: bool) -> EvidenceBundle {
    bundle_with_outcome(catalog, dirty, ValidationOutcome::Passed)
}

fn bundle_with_outcome(
    catalog: &ValidationCatalog,
    dirty: bool,
    outcome: ValidationOutcome,
) -> EvidenceBundle {
    let provenance = RunProvenance::new(RunProvenanceInput {
        repository: RepositoryState::new(GitCommit::parse("a".repeat(40)).unwrap(), dirty),
        catalog_digest: catalog.digest().unwrap(),
        host_triple: "test-host".to_owned(),
        tool_versions: vec![ToolVersion::new("validation-tests", "1").unwrap()],
        features: Vec::new(),
        seed: Some(7),
        fixture_digests: Vec::new(),
        log_digests: vec![
            NamedDigest::new(
                "validation-cli",
                EvidenceDigest::from_bytes(b"validation-cli-log"),
            )
            .unwrap(),
        ],
    })
    .unwrap();
    let run = RunIdentity::new(
        "validation-cli-run",
        EvidenceDigest::from_bytes(b"subject"),
        "validation-tests",
        "host",
        provenance,
    )
    .unwrap();
    let subject =
        EvidenceSubject::new(evidence_id(), requirement_id(), oracle_id(), "host").unwrap();
    let artifact = EvidenceArtifact::new(
        "memory://validation-cli",
        "application/json",
        b"{\"passed\":true}".to_vec(),
    )
    .unwrap();
    let targets =
        TargetCardinality::new("scenario", 1, vec!["runtime-transition".to_owned()]).unwrap();
    let mapping = EvidenceMapping::new(&run, subject, outcome, artifact, targets).unwrap();
    EvidenceBundle::new(run, vec![mapping]).unwrap()
}

fn requirement_id() -> RequirementId {
    RequirementId::parse("cli.validation.host").unwrap()
}

fn evidence_id() -> EvidenceDefinitionId {
    EvidenceDefinitionId::parse("evidence.cli-host").unwrap()
}

fn oracle_id() -> OracleId {
    OracleId::parse("host-oracle").unwrap()
}

fn completeness_inventory(catalog: &ValidationCatalog) -> CompletenessInventory {
    let subject = WorkspaceSubject::crate_package("acacia-validation").unwrap();
    let registrations = catalog
        .requirements
        .iter()
        .flat_map(|requirement| {
            requirement.evidence.iter().map(|evidence| {
                EvidenceRegistration::new(evidence.id.clone(), Some(requirement.id.clone()))
            })
        })
        .collect::<Vec<_>>();
    let evidence_ids = registrations
        .iter()
        .map(|registration| registration.id().clone())
        .collect();
    CompletenessInventory::new(
        catalog.digest().unwrap(),
        vec![subject.clone()],
        vec![CoverageMapping::new(subject, evidence_ids)],
        Vec::new(),
        registrations,
        Vec::new(),
    )
}

fn path_arg(path: &Path) -> String {
    path.to_str().unwrap().to_owned()
}

struct FixtureDirectory {
    root: PathBuf,
}

impl FixtureDirectory {
    fn new() -> Self {
        let sequence = FIXTURE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "acacia-validation-cli-{}-{sequence}",
            std::process::id()
        ));
        if root.exists() {
            fs::remove_dir_all(&root).unwrap();
        }
        fs::create_dir_all(&root).unwrap();
        Self {
            root: fs::canonicalize(root).unwrap(),
        }
    }

    fn write(&self, relative: &str, contents: &str) -> PathBuf {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, contents).unwrap();
        path
    }
}

impl Drop for FixtureDirectory {
    fn drop(&mut self) {
        if self.root.exists() {
            fs::remove_dir_all(&self.root).unwrap();
        }
    }
}

struct FixtureRepository {
    directory: FixtureDirectory,
}

impl FixtureRepository {
    fn new() -> Self {
        let repository = Self {
            directory: FixtureDirectory::new(),
        };
        repository.git(&["init", "--quiet"]);
        repository.git(&["config", "user.name", "Validation CLI Tests"]);
        repository.git(&["config", "user.email", "validation-cli@example.invalid"]);
        repository
    }

    fn path(&self) -> &Path {
        &self.directory.root
    }

    fn write(&self, relative: &str, contents: &str) {
        self.directory.write(relative, contents);
    }

    fn commit(&self, message: &str) -> String {
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "-m", message]);
        self.git(&["rev-parse", "HEAD"]).trim().to_owned()
    }

    fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(self.path())
            .args(args)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }
}
