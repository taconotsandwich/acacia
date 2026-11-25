use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime},
};

use crate::{
    CandidatePresence, RequirementId, SpecificationCandidate, SpecificationCandidateId,
    SpecificationScanner, SpecificationSnapshot, SpecificationSnapshotSource,
    SpecificationTriageDecision, SpecificationTriageError, SpecificationTriageLedger,
    SpecificationTriageState, ValidationCatalog, representative_catalog,
};

static REPOSITORY_COUNTER: AtomicU64 = AtomicU64::new(0);

#[test]
fn revision_scans_committed_bytes_while_worktree_scans_record_dirty_provenance() {
    let repository = FixtureRepository::new();
    repository.write(
        "specs/runtime.md",
        "# Runtime\n\nThe committed runtime claim is authoritative input text.\n",
    );
    let commit = repository.commit("initial specification");
    repository.write(
        "specs/runtime.md",
        "# Runtime\n\nThe dirty overlay must not leak into a revision scan.\n",
    );

    let revision = SpecificationScanner::scan_revision(repository.path(), &commit).unwrap();
    assert_eq!(revision.candidates.len(), 1);
    assert!(
        revision.candidates[0]
            .claim
            .contains("committed runtime claim")
    );
    assert!(!revision.candidates[0].claim.contains("dirty overlay"));
    match &revision.source {
        SpecificationSnapshotSource::GitRevision {
            requested_revision,
            commit: resolved,
            ..
        } => {
            assert_eq!(requested_revision, &commit);
            assert_eq!(resolved, &commit);
        }
        other => panic!("expected revision provenance, got {other:?}"),
    }
    assert!(!revision.source.is_dirty());

    let worktree = SpecificationScanner::scan_worktree(repository.path().join("specs")).unwrap();
    assert_eq!(worktree.candidates.len(), 1);
    assert!(worktree.candidates[0].claim.contains("dirty overlay"));
    match &worktree.source {
        SpecificationSnapshotSource::Worktree {
            dirty,
            dirty_paths,
            selected_path,
            ..
        } => {
            assert!(*dirty);
            assert_eq!(selected_path, &repository.path().join("specs"));
            assert!(dirty_paths.contains(&PathBuf::from("specs/runtime.md")));
        }
        other => panic!("expected worktree provenance, got {other:?}"),
    }
}

#[test]
fn worktree_scans_leave_the_index_untouched() {
    let repository = FixtureRepository::new();
    repository.write("specs/runtime.md", "# Runtime\n\nA committed claim.\n");
    repository.commit("initial specification");
    let index = repository.path().join(".git/index");
    let before = fs::read(&index).unwrap();
    fs::File::options()
        .write(true)
        .open(repository.path().join("specs/runtime.md"))
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(24 * 60 * 60))
        .unwrap();

    let snapshot = SpecificationScanner::scan_worktree(repository.path()).unwrap();
    assert!(!snapshot.source.is_dirty());
    assert!(
        fs::read(&index).unwrap() == before,
        "the scan rewrote the index"
    );
    // A plain status refreshes the stale entry, so the check above can fail.
    repository.git(&["status"]);
    assert!(fs::read(&index).unwrap() != before, "status kept the index");
}

#[test]
fn explicitly_selected_worktree_scope_excludes_unrelated_documents_and_dirt() {
    let repository = FixtureRepository::new();
    repository.write("selected/runtime.md", "# Runtime\n\nSelected claim.\n");
    repository.write("outside.md", "# Outside\n\nOutside claim.\n");
    repository.commit("scoped specification");
    repository.write("outside.md", "# Outside\n\nDirty outside claim.\n");

    let clean_selection =
        SpecificationScanner::scan_worktree(repository.path().join("selected")).unwrap();
    assert_eq!(clean_selection.candidates.len(), 1);
    assert_eq!(
        clean_selection.candidates[0].normalized_claim,
        "Selected claim."
    );
    assert!(!clean_selection.source.is_dirty());

    repository.write(
        "selected/runtime.md",
        "# Runtime\n\nDirty selected claim.\n",
    );
    let dirty_selection =
        SpecificationScanner::scan_worktree(repository.path().join("selected")).unwrap();
    assert!(dirty_selection.source.is_dirty());
    assert!(
        dirty_selection.candidates[0]
            .normalized_claim
            .contains("Dirty selected")
    );
}

#[test]
fn heading_syntax_and_line_movement_do_not_change_candidate_identity() {
    let repository = FixtureRepository::new();
    repository.write(
        "runtime.md",
        "# Runtime Requirements\n\nA project enters play mode deterministically.\n",
    );
    let commit = repository.commit("atx heading");
    let committed = SpecificationScanner::scan_revision(repository.path(), &commit).unwrap();
    let committed_candidate = only_candidate(&committed);

    repository.write(
        "runtime.md",
        "\n\n\nRuntime requirements:\n=====================\n\n\nA project enters play mode deterministically.\n",
    );
    let moved = SpecificationScanner::scan_worktree(repository.path()).unwrap();
    let moved_candidate = only_candidate(&moved);

    assert_eq!(moved_candidate.id, committed_candidate.id);
    assert_eq!(
        moved_candidate.content_digest,
        committed_candidate.content_digest
    );
    assert_ne!(
        moved_candidate.locations[0].line_start,
        committed_candidate.locations[0].line_start
    );
    assert_eq!(
        moved_candidate.locations[0].heading_path,
        vec!["runtime requirements"]
    );
}

#[test]
fn scanning_only_discovers_pending_candidates_and_never_accepts_them() {
    let repository = FixtureRepository::new();
    repository.write(
        "runtime.md",
        "# Runtime\n\nA discovered claim still requires an explicit decision.\n",
    );
    repository.commit("pending candidate");
    let snapshot = SpecificationScanner::scan_worktree(repository.path()).unwrap();

    let mut ledger = SpecificationTriageLedger::new();
    let reconciliation = ledger.reconcile(&snapshot);
    assert_eq!(reconciliation.added.len(), 1);
    assert!(!ledger.active_triage_is_complete(&triage_catalog()));
    let record = ledger.record(&snapshot.candidates[0].id).unwrap();
    assert_eq!(record.triage, SpecificationTriageState::Pending);
    assert!(record.decisions.is_empty());
}

#[test]
fn a_changed_claim_keeps_its_anchor_but_returns_to_pending_triage() {
    let repository = FixtureRepository::new();
    repository.write(
        "runtime.md",
        "# Runtime\n\nThe runtime advances exactly one fixed step.\n",
    );
    let commit = repository.commit("initial claim");
    let initial = SpecificationScanner::scan_revision(repository.path(), &commit).unwrap();
    let candidate_id = only_candidate(&initial).id.clone();

    let mut ledger = SpecificationTriageLedger::new();
    ledger.reconcile(&initial);
    let catalog = triage_catalog();
    ledger
        .decide(
            &candidate_id,
            SpecificationTriageDecision::MappedRequirement {
                requirement_id: mapped_requirement_id(&catalog),
            },
            &catalog,
        )
        .unwrap();

    repository.write(
        "runtime.md",
        "# Runtime\n\nThe runtime advances exactly two fixed steps.\n",
    );
    let changed = SpecificationScanner::scan_worktree(repository.path()).unwrap();
    assert_eq!(only_candidate(&changed).id, candidate_id);
    let reconciliation = ledger.reconcile(&changed);
    assert_eq!(reconciliation.changed, vec![candidate_id.clone()]);

    let record = ledger.record(&candidate_id).unwrap();
    assert_eq!(record.triage, SpecificationTriageState::Pending);
    assert!(record.candidate.claim.contains("two fixed steps"));
    assert_eq!(record.versions.len(), 1);
    assert!(
        record.versions[0]
            .candidate
            .claim
            .contains("one fixed step")
    );
    assert!(matches!(
        record.versions[0].triage,
        SpecificationTriageState::Decided(SpecificationTriageDecision::MappedRequirement { .. })
    ));
}

#[test]
fn removed_claims_and_their_triage_remain_in_ledger_history() {
    let repository = FixtureRepository::new();
    repository.write(
        "obsolete.md",
        "# Obsolete\n\nThis legacy behavior is no longer supported.\n",
    );
    repository.commit("legacy claim");
    let snapshot = SpecificationScanner::scan_worktree(repository.path()).unwrap();
    let candidate_id = only_candidate(&snapshot).id.clone();

    let mut ledger = SpecificationTriageLedger::new();
    ledger.reconcile(&snapshot);
    let decision = SpecificationTriageDecision::RejectedStale {
        rationale: "the current runtime deliberately removed this behavior".to_owned(),
    };
    ledger
        .decide(&candidate_id, decision.clone(), &triage_catalog())
        .unwrap();

    repository.remove("obsolete.md");
    let without_claim = SpecificationScanner::scan_worktree(repository.path()).unwrap();
    assert!(without_claim.candidates.is_empty());
    let reconciliation = ledger.reconcile(&without_claim);
    assert_eq!(reconciliation.removed, vec![candidate_id.clone()]);

    let record = ledger.record(&candidate_id).unwrap();
    assert_eq!(record.presence, CandidatePresence::Removed);
    assert_eq!(record.triage, SpecificationTriageState::Decided(decision));
    assert!(record.candidate.claim.contains("legacy behavior"));
    assert_eq!(record.versions.len(), 1);
    assert_eq!(record.versions[0].presence, CandidatePresence::Active);
    assert!(record.removed_in_snapshot.is_some());
}

#[test]
fn every_active_candidate_requires_one_of_the_explicit_triage_decisions() {
    let repository = FixtureRepository::new();
    repository.write(
        "triage.md",
        "\
# Mapped

Mapped claim.

# Duplicate

Duplicate claim.

# Context

Context-only text.

# Stale

Stale claim.

# Contradiction

Contradictory claim.

# Dispute

Disputed claim.
",
    );
    repository.commit("triage cases");
    let snapshot = SpecificationScanner::scan_worktree(repository.path()).unwrap();
    assert_eq!(snapshot.candidates.len(), 6);
    let candidates = candidates_by_claim(&snapshot);
    let mapped = candidates["Mapped claim."].clone();

    let mut ledger = SpecificationTriageLedger::new();
    ledger.reconcile(&snapshot);
    let catalog = triage_catalog();
    ledger
        .decide(
            &mapped,
            SpecificationTriageDecision::MappedRequirement {
                requirement_id: mapped_requirement_id(&catalog),
            },
            &catalog,
        )
        .unwrap();
    ledger
        .decide(
            &candidates["Duplicate claim."],
            SpecificationTriageDecision::Duplicate {
                canonical_candidate_id: mapped,
                rationale: "restates the mapped claim".to_owned(),
            },
            &catalog,
        )
        .unwrap();
    ledger
        .decide(
            &candidates["Context-only text."],
            SpecificationTriageDecision::NonRequirement {
                rationale: "descriptive context, not normative behavior".to_owned(),
            },
            &catalog,
        )
        .unwrap();
    ledger
        .decide(
            &candidates["Stale claim."],
            SpecificationTriageDecision::RejectedStale {
                rationale: "superseded by the repository contract".to_owned(),
            },
            &catalog,
        )
        .unwrap();
    ledger
        .decide(
            &candidates["Contradictory claim."],
            SpecificationTriageDecision::Contradictory {
                rationale: "conflicts with current observable behavior".to_owned(),
            },
            &catalog,
        )
        .unwrap();
    ledger
        .decide(
            &candidates["Disputed claim."],
            SpecificationTriageDecision::Disputed {
                rationale: "requires an owner decision".to_owned(),
            },
            &catalog,
        )
        .unwrap();

    assert!(ledger.active_triage_is_complete(&catalog));
    assert!(ledger.pending_active_ids().is_empty());
    assert!(
        ledger
            .records()
            .values()
            .all(|record| matches!(record.triage, SpecificationTriageState::Decided(_)))
    );
}

#[test]
fn a_plausible_requirement_id_cannot_substitute_for_a_catalog_target() {
    let repository = FixtureRepository::new();
    repository.write(
        "runtime.md",
        "# Runtime\n\nThe runtime advances one fixed step.\n",
    );
    repository.commit("mapped candidate");
    let snapshot = SpecificationScanner::scan_worktree(repository.path()).unwrap();
    let candidate_id = only_candidate(&snapshot).id.clone();
    let mut ledger = SpecificationTriageLedger::new();
    ledger.reconcile(&snapshot);
    let catalog = triage_catalog();
    let substituted = RequirementId::parse("build.pipeline.stages-unlisted").unwrap();

    let error = ledger
        .decide(
            &candidate_id,
            SpecificationTriageDecision::MappedRequirement {
                requirement_id: substituted.clone(),
            },
            &catalog,
        )
        .unwrap_err();

    assert_eq!(
        error,
        SpecificationTriageError::UnknownRequirement(substituted)
    );
    assert!(!ledger.active_triage_is_complete(&catalog));
}

#[test]
fn a_pending_candidate_cannot_substitute_for_the_mapped_duplicate_target() {
    let repository = FixtureRepository::new();
    repository.write(
        "runtime.md",
        "\
# Canonical

Canonical mapped claim.

# Plausible

Plausible but pending claim.

# Duplicate

Duplicate claim.
",
    );
    repository.commit("duplicate candidates");
    let snapshot = SpecificationScanner::scan_worktree(repository.path()).unwrap();
    let candidates = candidates_by_claim(&snapshot);
    let canonical = candidates["Canonical mapped claim."].clone();
    let plausible = candidates["Plausible but pending claim."].clone();
    let duplicate = candidates["Duplicate claim."].clone();
    let mut ledger = SpecificationTriageLedger::new();
    ledger.reconcile(&snapshot);
    let catalog = triage_catalog();
    ledger
        .decide(
            &canonical,
            SpecificationTriageDecision::MappedRequirement {
                requirement_id: mapped_requirement_id(&catalog),
            },
            &catalog,
        )
        .unwrap();

    let error = ledger
        .decide(
            &duplicate,
            SpecificationTriageDecision::Duplicate {
                canonical_candidate_id: plausible.clone(),
                rationale: "looks like the same runtime topic".to_owned(),
            },
            &catalog,
        )
        .unwrap_err();

    assert_eq!(
        error,
        SpecificationTriageError::UnmappedDuplicateTarget(plausible)
    );
    assert!(!ledger.active_triage_is_complete(&catalog));
}

fn triage_catalog() -> ValidationCatalog {
    representative_catalog("triage-test-revision")
}

fn mapped_requirement_id(catalog: &ValidationCatalog) -> RequirementId {
    catalog.requirements[0].id.clone()
}

fn only_candidate(snapshot: &SpecificationSnapshot) -> &SpecificationCandidate {
    assert_eq!(snapshot.candidates.len(), 1);
    &snapshot.candidates[0]
}

fn candidates_by_claim(
    snapshot: &SpecificationSnapshot,
) -> BTreeMap<String, SpecificationCandidateId> {
    snapshot
        .candidates
        .iter()
        .map(|candidate| (candidate.normalized_claim.clone(), candidate.id.clone()))
        .collect()
}

struct FixtureRepository {
    root: PathBuf,
}

impl FixtureRepository {
    fn new() -> Self {
        let sequence = REPOSITORY_COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "acacia-validation-specification-{}-{sequence}",
            std::process::id()
        ));
        if root.exists() {
            fs::remove_dir_all(&root).unwrap();
        }
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let repository = Self { root };
        repository.git(&["init", "--quiet"]);
        repository.git(&["config", "user.name", "Acacia Validation Tests"]);
        repository.git(&["config", "user.email", "validation-tests@example.invalid"]);
        repository
    }

    fn path(&self) -> &Path {
        &self.root
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, contents).unwrap();
    }

    fn remove(&self, relative: &str) {
        fs::remove_file(self.root.join(relative)).unwrap();
    }

    fn commit(&self, message: &str) -> String {
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "-m", message]);
        self.git(&["rev-parse", "HEAD"]).trim().to_owned()
    }

    fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(&self.root)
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

impl Drop for FixtureRepository {
    fn drop(&mut self) {
        if self.root.exists() {
            fs::remove_dir_all(&self.root).unwrap();
        }
    }
}
