fn run_git(root: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(root)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("run git");
    assert!(status.success(), "git {args:?} failed");
}

fn init_scratch_repo() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    run_git(root, &["init"]);
    run_git(root, &["config", "user.email", "test@example.com"]);
    run_git(root, &["config", "user.name", "Cache Test"]);
    run_git(root, &["config", "commit.gpgsign", "false"]);
    std::fs::write(root.join("tracked.txt"), b"one\n").unwrap();
    run_git(root, &["add", "tracked.txt"]);
    run_git(root, &["commit", "-m", "initial"]);
    temp
}

fn init_scoped_repo() -> tempfile::TempDir {
    let temp = init_scratch_repo();
    let root = temp.path();
    std::fs::create_dir_all(root.join("inside")).unwrap();
    std::fs::create_dir_all(root.join("outside")).unwrap();
    std::fs::write(root.join("inside").join("a.txt"), b"a\n").unwrap();
    std::fs::write(root.join("outside").join("b.txt"), b"b\n").unwrap();
    run_git(root, &["add", "inside", "outside"]);
    run_git(root, &["commit", "-m", "scoped"]);
    temp
}

fn scoped_fingerprint(root: &Path, pathspecs: &[&str], salt: &str) -> String {
    let pathspecs: Vec<String> = pathspecs.iter().map(|path| (*path).to_string()).collect();
    FingerprintMemo::default()
        .fingerprint(root, &pathspecs, salt)
        .expect("fingerprint the scratch repo")
}

#[test]
fn fingerprint_is_stable_across_calls_and_changes_with_the_tree() {
    let temp = init_scratch_repo();
    let root = temp.path();

    let first = scoped_fingerprint(root, &["."], "salt");
    let again = scoped_fingerprint(root, &["."], "salt");
    assert_eq!(first, again, "identical tree must fingerprint identically");

    std::fs::write(root.join("tracked.txt"), b"two\n").unwrap();
    let modified = scoped_fingerprint(root, &["."], "salt");
    assert_ne!(
        first, modified,
        "a tracked edit must invalidate the fingerprint"
    );

    std::fs::write(root.join("untracked.txt"), b"new\n").unwrap();
    let with_untracked = scoped_fingerprint(root, &["."], "salt");
    assert_ne!(
        modified, with_untracked,
        "a new untracked file must invalidate the fingerprint"
    );
}

#[test]
fn fingerprint_tracks_only_the_pathspecs_it_was_given() {
    let temp = init_scoped_repo();
    let root = temp.path();

    let first = scoped_fingerprint(root, &["inside"], "salt");

    std::fs::write(root.join("outside").join("b.txt"), b"changed\n").unwrap();
    std::fs::write(root.join("outside").join("new.txt"), b"new\n").unwrap();
    assert_eq!(
        first,
        scoped_fingerprint(root, &["inside"], "salt"),
        "work outside the pathspecs must not invalidate the fingerprint"
    );

    std::fs::write(root.join("inside").join("a.txt"), b"changed\n").unwrap();
    assert_ne!(
        first,
        scoped_fingerprint(root, &["inside"], "salt"),
        "an edit under the pathspecs must invalidate the fingerprint"
    );
}

#[test]
fn fingerprint_survives_commits_that_leave_the_pathspecs_alone() {
    let temp = init_scoped_repo();
    let root = temp.path();

    let first = scoped_fingerprint(root, &["inside"], "salt");

    run_git(root, &["commit", "--allow-empty", "-m", "message only"]);
    assert_eq!(
        first,
        scoped_fingerprint(root, &["inside"], "salt"),
        "a commit that changes no file must not invalidate the fingerprint"
    );

    std::fs::write(root.join("outside").join("b.txt"), b"changed\n").unwrap();
    run_git(root, &["add", "outside/b.txt"]);
    run_git(root, &["commit", "-m", "unrelated"]);
    assert_eq!(
        first,
        scoped_fingerprint(root, &["inside"], "salt"),
        "committing outside the pathspecs must not invalidate the fingerprint"
    );
}

#[test]
fn fingerprint_changes_with_the_salt() {
    let temp = init_scratch_repo();
    let root = temp.path();

    assert_ne!(
        scoped_fingerprint(root, &["."], "cargo\nclippy"),
        scoped_fingerprint(root, &["."], "cargo\nclippy\n-D warnings"),
        "a different salt must produce a different fingerprint"
    );
}

#[test]
fn cache_load_is_empty_when_file_is_missing() {
    let temp = tempfile::tempdir().unwrap();
    let cache = StepCache::load(temp.path());
    assert!(!cache.contains("anything", "fp-a"));
}

#[test]
fn cache_load_is_empty_when_json_is_corrupt() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("target").join("acacia-dev");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("step-cache.json"), b"{ not json").unwrap();

    let cache = StepCache::load(temp.path());
    assert!(!cache.contains("anything", "fp-a"));
}

#[test]
fn cache_load_is_empty_for_the_previous_file_format() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("target").join("acacia-dev");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("step-cache.json"),
        br#"{"fingerprint":"fp-a","passed":["old step"]}"#,
    )
    .unwrap();

    let cache = StepCache::load(temp.path());
    assert!(!cache.contains("old step", "fp-a"));
    assert!(!cache.contains("old step", "fp-b"));
}

#[test]
fn cache_entry_is_reused_only_for_its_own_fingerprint() {
    let temp = tempfile::tempdir().unwrap();
    let mut original = StepCache::load(temp.path());
    original.record("passed step", "fp-a");
    original.save();

    let reloaded = StepCache::load(temp.path());
    assert!(reloaded.contains("passed step", "fp-a"));
    assert!(!reloaded.contains("passed step", "fp-b"));
}

#[test]
fn cache_record_save_reload_round_trips() {
    let temp = tempfile::tempdir().unwrap();
    let mut cache = StepCache::load(temp.path());
    cache.record("first", "fp-a");
    cache.record("second", "fp-b");
    cache.save();

    let reloaded = StepCache::load(temp.path());
    assert!(reloaded.contains("first", "fp-a"));
    assert!(reloaded.contains("second", "fp-b"));
    assert!(!reloaded.contains("first", "fp-b"));
    assert!(!reloaded.contains("third", "fp-a"));
}

#[test]
fn seeded_cache_reports_cached_without_executing() {
    let temp = tempfile::tempdir().unwrap();
    let mut cache = StepCache::load(temp.path());
    cache.record("test.fixture", "fp");

    // "false" exits nonzero; a Cached outcome proves the step was never spawned.
    let step = test_step("would fail if run", "false", vec![]);
    let report = run_or_reuse_step(
        &step,
        temp.path(),
        &StepRunConfig {
            index: 0,
            timeout: Duration::from_secs(5),
            log_dir: Some(temp.path()),
        },
        Some(StepCacheEntry {
            cache: &mut cache,
            fingerprint: "fp",
            reuse: true,
        }),
    )
    .unwrap();

    assert_eq!(report.outcome, StepOutcome::Cached);
    assert!(
        report.evidence.is_none(),
        "a cache hit must not claim freshly parsed evidence"
    );
    assert!(report.stdout_log.is_none());
    assert!(report.stderr_log.is_none());
}

#[test]
fn step_runs_when_its_recorded_fingerprint_is_stale() {
    let temp = tempfile::tempdir().unwrap();
    let mut cache = StepCache::load(temp.path());
    cache.record("test.fixture", "fp-old");

    let step = test_step("changed inputs", "false", vec![]);
    let report = run_or_reuse_step(
        &step,
        temp.path(),
        &StepRunConfig {
            index: 0,
            timeout: Duration::from_secs(5),
            log_dir: Some(temp.path()),
        },
        Some(StepCacheEntry {
            cache: &mut cache,
            fingerprint: "fp-new",
            reuse: true,
        }),
    )
    .unwrap();

    assert!(
        matches!(report.outcome, StepOutcome::Failed(_)),
        "a stale fingerprint must execute the step: {:?}",
        report.outcome
    );
}

#[test]
fn no_cache_step_runs_even_when_seeded() {
    let temp = tempfile::tempdir().unwrap();
    let mut cache = StepCache::load(temp.path());
    cache.record("test.fixture", "fp");

    let step = test_step("gpu readback", "false", vec![]).no_cache();
    let report = run_or_reuse_step(
        &step,
        temp.path(),
        &StepRunConfig {
            index: 0,
            timeout: Duration::from_secs(5),
            log_dir: Some(temp.path()),
        },
        Some(StepCacheEntry {
            cache: &mut cache,
            fingerprint: "fp",
            reuse: true,
        }),
    )
    .unwrap();

    assert!(
        matches!(report.outcome, StepOutcome::Failed(_)),
        "no_cache step must execute despite a seeded name: {:?}",
        report.outcome
    );
}

#[test]
fn passing_step_is_recorded_into_the_cache_file() {
    let temp = tempfile::tempdir().unwrap();
    let mut cache = StepCache::load(temp.path());

    let step = test_step("cache me", "true", vec![]);
    let report = run_or_reuse_step(
        &step,
        temp.path(),
        &StepRunConfig {
            index: 0,
            timeout: Duration::from_secs(5),
            log_dir: Some(temp.path()),
        },
        Some(StepCacheEntry {
            cache: &mut cache,
            fingerprint: "fp",
            reuse: true,
        }),
    )
    .unwrap();

    assert_eq!(report.outcome, StepOutcome::Passed);
    assert!(cache.contains("test.fixture", "fp"));

    let reloaded = StepCache::load(temp.path());
    assert!(
        reloaded.contains("test.fixture", "fp"),
        "pass must be written through"
    );
}

#[test]
fn all_ignores_the_recorded_pass_and_records_the_fresh_one() {
    let temp = tempfile::tempdir().unwrap();
    let mut cache = StepCache::load(temp.path());
    // Seeded in memory only, so the cache file exists afterwards only if this run wrote it.
    cache.record("test.fixture", "fp");

    let step = test_step("re-run me", "true", vec![]);
    let report = run_or_reuse_step(
        &step,
        temp.path(),
        &StepRunConfig {
            index: 0,
            timeout: Duration::from_secs(5),
            log_dir: Some(temp.path()),
        },
        Some(StepCacheEntry {
            cache: &mut cache,
            fingerprint: "fp",
            reuse: false,
        }),
    )
    .unwrap();

    assert_eq!(
        report.outcome,
        StepOutcome::Passed,
        "--all must execute a step whose pass is already recorded"
    );
    let reloaded = StepCache::load(temp.path());
    assert!(
        reloaded.contains("test.fixture", "fp"),
        "--all must record the fresh pass"
    );
}

#[test]
fn all_leaves_no_step_reusable_for_the_prewarm() {
    let temp = tempfile::tempdir().unwrap();
    let mut cache = StepCache::load(temp.path());
    cache.record_with_artifacts(
        "test.fixture",
        "compile-only",
        "fp",
        std::collections::BTreeMap::new(),
    );
    let steps = vec![
        test_step("warm step", "cargo", vec!["check"])
            .with_evidence(EvidencePolicy::CompileOnly),
    ];
    let fingerprints = vec![Some("fp".to_string())];

    assert_eq!(
        reusable_step_ids(temp.path(), &steps, &fingerprints, Some(&cache), true)
            .into_iter()
            .collect::<Vec<_>>(),
        vec!["test.fixture"]
    );
    assert!(
        reusable_step_ids(temp.path(), &steps, &fingerprints, Some(&cache), false).is_empty(),
        "--all must prewarm every step"
    );
}

#[test]
fn reusable_prewarm_identity_uses_step_ids_when_displays_collide() {
    let temp = tempfile::tempdir().unwrap();
    let mut cache = StepCache::load(temp.path());
    cache.record_with_artifacts(
        "test.fixture",
        "compile-only",
        "first",
        std::collections::BTreeMap::new(),
    );
    let first = test_step("same display", "cargo", vec!["check"])
        .with_evidence(EvidencePolicy::CompileOnly);
    let mut second = test_step("same display", "cargo", vec!["check"])
        .with_evidence(EvidencePolicy::CompileOnly);
    second.id = StepId::new("test.second-fixture");
    let steps = vec![first, second];
    let fingerprints = vec![Some("first".to_owned()), Some("second".to_owned())];

    assert_eq!(
        reusable_step_ids(temp.path(), &steps, &fingerprints, Some(&cache), true)
            .into_iter()
            .collect::<Vec<_>>(),
        vec!["test.fixture"]
    );
}

#[test]
fn cached_artifact_producer_reexecutes_when_its_output_is_missing() {
    let temp = tempfile::tempdir().unwrap();
    let mut cache = StepCache::load(temp.path());
    let step = test_step(
        "fixture worker",
        "sh",
        vec![
            "-c",
            "mkdir -p target; printf worker > target/fixture-worker",
        ],
    )
    .producing_workspace_artifact("target/fixture-worker");

    let first = run_or_reuse_step(
        &step,
        temp.path(),
        &StepRunConfig {
            index: 0,
            timeout: Duration::from_secs(5),
            log_dir: Some(temp.path()),
        },
        Some(StepCacheEntry {
            cache: &mut cache,
            fingerprint: "fp",
            reuse: true,
        }),
    )
    .unwrap();
    assert_eq!(first.outcome, StepOutcome::Passed);
    std::fs::remove_file(temp.path().join("target/fixture-worker")).unwrap();

    let second = run_or_reuse_step(
        &step,
        temp.path(),
        &StepRunConfig {
            index: 1,
            timeout: Duration::from_secs(5),
            log_dir: Some(temp.path()),
        },
        Some(StepCacheEntry {
            cache: &mut cache,
            fingerprint: "fp",
            reuse: true,
        }),
    )
    .unwrap();

    assert_eq!(
        second.outcome,
        StepOutcome::Passed,
        "a missing producer artifact must force fresh execution"
    );
}

#[test]
fn cached_artifact_producer_is_reused_while_its_output_exists() {
    let temp = tempfile::tempdir().unwrap();
    let mut cache = StepCache::load(temp.path());
    let step = test_step(
        "fixture worker",
        "sh",
        vec![
            "-c",
            "mkdir -p target; printf worker > target/fixture-worker",
        ],
    )
    .producing_workspace_artifact("target/fixture-worker");

    let first = run_or_reuse_step(
        &step,
        temp.path(),
        &StepRunConfig {
            index: 0,
            timeout: Duration::from_secs(5),
            log_dir: Some(temp.path()),
        },
        Some(StepCacheEntry {
            cache: &mut cache,
            fingerprint: "fp",
            reuse: true,
        }),
    )
    .unwrap();
    assert_eq!(first.outcome, StepOutcome::Passed);

    let second = run_or_reuse_step(
        &step,
        temp.path(),
        &StepRunConfig {
            index: 1,
            timeout: Duration::from_secs(5),
            log_dir: Some(temp.path()),
        },
        Some(StepCacheEntry {
            cache: &mut cache,
            fingerprint: "fp",
            reuse: true,
        }),
    )
    .unwrap();

    assert_eq!(second.outcome, StepOutcome::Cached);
}

#[test]
fn changed_producer_artifact_digest_forces_fresh_execution() {
    let temp = tempfile::tempdir().unwrap();
    let mut cache = StepCache::load(temp.path());
    let step = test_step(
        "fixture worker",
        "sh",
        vec![
            "-c",
            "mkdir -p target; printf worker > target/fixture-worker",
        ],
    )
    .producing_workspace_artifact("target/fixture-worker");

    let first = run_or_reuse_step(
        &step,
        temp.path(),
        &StepRunConfig {
            index: 0,
            timeout: Duration::from_secs(5),
            log_dir: Some(temp.path()),
        },
        Some(StepCacheEntry {
            cache: &mut cache,
            fingerprint: "fp",
            reuse: true,
        }),
    )
    .unwrap();
    assert_eq!(first.outcome, StepOutcome::Passed);
    std::fs::write(temp.path().join("target/fixture-worker"), b"tampered").unwrap();

    let second = run_or_reuse_step(
        &step,
        temp.path(),
        &StepRunConfig {
            index: 1,
            timeout: Duration::from_secs(5),
            log_dir: Some(temp.path()),
        },
        Some(StepCacheEntry {
            cache: &mut cache,
            fingerprint: "fp",
            reuse: true,
        }),
    )
    .unwrap();

    assert_eq!(
        second.outcome,
        StepOutcome::Passed,
        "a changed artifact digest must force fresh execution"
    );
}

#[test]
fn artifact_consumer_cache_tracks_required_artifact_digest() {
    let temp = tempfile::tempdir().unwrap();
    let artifact = temp.path().join("target/fixture-worker");
    std::fs::create_dir_all(artifact.parent().unwrap()).unwrap();
    std::fs::write(&artifact, b"worker-a").unwrap();
    let mut cache = StepCache::load(temp.path());
    let step = test_step("worker consumer", "true", vec![])
        .requiring_workspace_artifact("target/fixture-worker");

    let first = run_or_reuse_step(
        &step,
        temp.path(),
        &StepRunConfig {
            index: 0,
            timeout: Duration::from_secs(5),
            log_dir: Some(temp.path()),
        },
        Some(StepCacheEntry {
            cache: &mut cache,
            fingerprint: "fp",
            reuse: true,
        }),
    )
    .unwrap();
    assert_eq!(first.outcome, StepOutcome::Passed);

    let unchanged = run_or_reuse_step(
        &step,
        temp.path(),
        &StepRunConfig {
            index: 1,
            timeout: Duration::from_secs(5),
            log_dir: Some(temp.path()),
        },
        Some(StepCacheEntry {
            cache: &mut cache,
            fingerprint: "fp",
            reuse: true,
        }),
    )
    .unwrap();
    assert_eq!(unchanged.outcome, StepOutcome::Cached);

    std::fs::write(&artifact, b"worker-b").unwrap();
    let changed = run_or_reuse_step(
        &step,
        temp.path(),
        &StepRunConfig {
            index: 2,
            timeout: Duration::from_secs(5),
            log_dir: Some(temp.path()),
        },
        Some(StepCacheEntry {
            cache: &mut cache,
            fingerprint: "fp",
            reuse: true,
        }),
    )
    .unwrap();

    assert_eq!(
        changed.outcome,
        StepOutcome::Passed,
        "a changed required artifact must invalidate the consumer pass"
    );
}
#[test]
fn cache_identity_binds_the_qualification_implementation() {
    let root = workspace_root().unwrap();
    let identity = qualification_implementation_identity(&root)
        .expect("qualification sources must have a content identity");

    assert_eq!(identity.len(), 40);
    assert!(identity.bytes().all(|byte| byte.is_ascii_hexdigit()));
}
