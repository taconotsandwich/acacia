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

#[test]
fn fingerprint_is_stable_across_calls_and_changes_with_the_tree() {
    let temp = init_scratch_repo();
    let root = temp.path();

    let first = working_tree_fingerprint(root).expect("fingerprint the clean tree");
    let again = working_tree_fingerprint(root).expect("fingerprint the clean tree again");
    assert_eq!(first, again, "identical tree must fingerprint identically");

    std::fs::write(root.join("tracked.txt"), b"two\n").unwrap();
    let modified = working_tree_fingerprint(root).expect("fingerprint the modified tree");
    assert_ne!(first, modified, "a tracked edit must invalidate the fingerprint");

    std::fs::write(root.join("untracked.txt"), b"new\n").unwrap();
    let with_untracked = working_tree_fingerprint(root).expect("fingerprint with an untracked file");
    assert_ne!(
        modified, with_untracked,
        "a new untracked file must invalidate the fingerprint"
    );
}

#[test]
fn cache_load_is_empty_when_file_is_missing() {
    let temp = tempfile::tempdir().unwrap();
    let cache = StepCache::load(temp.path(), "fp-a".to_string());
    assert!(!cache.contains("anything"));
}

#[test]
fn cache_load_is_empty_when_json_is_corrupt() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("target").join("acacia-dev");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("step-cache.json"), b"{ not json").unwrap();

    let cache = StepCache::load(temp.path(), "fp-a".to_string());
    assert!(!cache.contains("anything"));
}

#[test]
fn cache_load_resets_on_fingerprint_mismatch() {
    let temp = tempfile::tempdir().unwrap();
    let mut original = StepCache::load(temp.path(), "fp-a".to_string());
    original.record("passed step");
    original.save();

    let reloaded_same = StepCache::load(temp.path(), "fp-a".to_string());
    assert!(reloaded_same.contains("passed step"));

    let reloaded_other = StepCache::load(temp.path(), "fp-b".to_string());
    assert!(!reloaded_other.contains("passed step"));
}

#[test]
fn cache_record_save_reload_round_trips() {
    let temp = tempfile::tempdir().unwrap();
    let mut cache = StepCache::load(temp.path(), "fp".to_string());
    cache.record("first");
    cache.record("second");
    cache.save();

    let reloaded = StepCache::load(temp.path(), "fp".to_string());
    assert!(reloaded.contains("first"));
    assert!(reloaded.contains("second"));
    assert!(!reloaded.contains("third"));
}

#[test]
fn seeded_cache_reports_cached_without_executing() {
    let temp = tempfile::tempdir().unwrap();
    let mut cache = StepCache::load(temp.path(), "fp".to_string());
    cache.record("would fail if run");

    // "false" exits nonzero; a Cached outcome proves the step was never spawned.
    let step = Step::command("would fail if run", "false", vec![]);
    let report = run_or_reuse_step(
        &step,
        temp.path(),
        &StepRunConfig {
            index: 0,
            timeout: Duration::from_secs(5),
            log_dir: Some(temp.path()),
        },
        Some(&mut cache),
    )
    .unwrap();

    assert_eq!(report.outcome, StepOutcome::Cached);
}

#[test]
fn no_cache_step_runs_even_when_seeded() {
    let temp = tempfile::tempdir().unwrap();
    let mut cache = StepCache::load(temp.path(), "fp".to_string());
    cache.record("gpu readback");

    let step = Step::command("gpu readback", "false", vec![]).no_cache();
    let report = run_or_reuse_step(
        &step,
        temp.path(),
        &StepRunConfig {
            index: 0,
            timeout: Duration::from_secs(5),
            log_dir: Some(temp.path()),
        },
        Some(&mut cache),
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
    let mut cache = StepCache::load(temp.path(), "fp".to_string());

    let step = Step::command("cache me", "true", vec![]);
    let report = run_or_reuse_step(
        &step,
        temp.path(),
        &StepRunConfig {
            index: 0,
            timeout: Duration::from_secs(5),
            log_dir: Some(temp.path()),
        },
        Some(&mut cache),
    )
    .unwrap();

    assert_eq!(report.outcome, StepOutcome::Passed);
    assert!(cache.contains("cache me"));

    let reloaded = StepCache::load(temp.path(), "fp".to_string());
    assert!(reloaded.contains("cache me"), "pass must be written through");
}
