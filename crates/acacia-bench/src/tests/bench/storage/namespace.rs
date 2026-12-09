use super::*;
use crate::bench::storage::{Artifact, Run, read, retention, write};
use serde_json::json;
use std::collections::BTreeMap;

#[path = "namespace_concurrent.rs"]
mod concurrent;

fn root(parent: &Path, name: &str) -> PathBuf {
    let root = parent.join(name);
    fs::create_dir_all(&root).unwrap();
    root
}

fn artifact_at(global: &Path, container: &Path, id: &str, input: &str) -> Artifact {
    let _shared = reserve_shared(global).unwrap();
    let directory = container.join(id);
    fs::create_dir_all(&directory).unwrap();
    let object: String = Sha256::digest(input.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    fs::create_dir_all(global.join("objects")).unwrap();
    fs::write(global.join("objects").join(&object), input).unwrap();
    fs::hard_link(global.join("objects").join(&object), directory.join("input")).unwrap();
    write(&directory.join("objects.json"), &BTreeMap::from([("input", object)])).unwrap();
    serde_json::from_value(json!({
        "id": id,
        "directory": directory,
        "provenance": "test-source",
        "fingerprint": {},
        "programs": []
    }))
    .unwrap()
}

fn artifact(home: &Path, id: &str, input: &str) -> Artifact {
    artifact_at(&global(home), &home.join("artifacts"), id, input)
}

fn run(id: &str, artifact: Artifact) -> Run {
    Run {
        id: id.into(),
        artifact,
        samples: Vec::new(),
        reference: None,
        baseline_name: None,
        sample_targets: BTreeMap::new(),
        absent: BTreeMap::new(),
    }
}

#[test]
fn worktrees_and_ci_attempts_have_independent_namespaces() {
    let temporary = tempfile::tempdir().unwrap();
    let home = temporary.path().join("store");
    let first_root = root(temporary.path(), "first");
    let second_root = root(temporary.path(), "second");
    let first = Namespace::open(&home, &first_root, "run").unwrap();
    let again = Namespace::open(&home, &first_root, "compare").unwrap();
    let second = Namespace::open(&home, &second_root, "build").unwrap();
    assert_eq!(first.directory, again.directory);
    assert_ne!(first.directory, second.directory);
    assert_eq!(global(&first.directory), home);
    assert_eq!(global(temporary.path()), temporary.path());
    assert_ne!(key(&first_root, Some("job-a")), key(&first_root, Some("job-b")));
    assert_ne!(key(&first_root, None), key(&first_root, Some("job-a")));
    assert_eq!(worktree(&first.directory).unwrap(), first_root);
}

#[test]
fn a_namespace_that_is_not_a_real_directory_is_refused() {
    let temporary = tempfile::tempdir().unwrap();
    let home = temporary.path().join("store");
    let worktree = root(temporary.path(), "worktree");
    let directory = Namespace::open(&home, &worktree, "run").unwrap().directory;
    fs::remove_dir_all(&directory).unwrap();
    fs::write(&directory, "file").unwrap();
    let Err(error) = Namespace::open(&home, &worktree, "run") else {
        panic!("a file in place of the namespace opened");
    };
    assert!(error.contains("benchmark namespace is not a real directory"), "{error}");
}

#[test]
fn a_busy_namespace_records_the_holder_without_locking_other_namespaces() {
    let temporary = tempfile::tempdir().unwrap();
    let home = temporary.path().join("store");
    let first = Namespace::open(&home, &root(temporary.path(), "first"), "run").unwrap();
    let second = Namespace::open(&home, &root(temporary.path(), "second"), "build").unwrap();
    let _first = reserve(&first.directory).unwrap();
    assert!(try_reserve(&first.directory).unwrap().is_none());
    assert!(try_reserve(&second.directory).unwrap().is_some());
    let path = first.directory.join("storage.lock");
    let owner: serde_json::Value = read(&owner_path(&path)).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().len(), 0);
    assert_eq!(owner["pid"], std::process::id());
    assert_eq!(owner["operation"], "run");
    assert!(owner["started"].as_str().is_some_and(|value| !value.is_empty()));
}

#[test]
fn busy_shared_store_locks_keep_holder_metadata_readable_outside_the_locked_file() {
    let temporary = tempfile::tempdir().unwrap();
    let home = temporary.path();
    let _held = reserve_shared(home).unwrap();
    let path = home.join("shared.lock");
    assert!(matches!(
        FileLock::try_lock(open_lock(&path).unwrap()),
        Err(TryLockError::WouldBlock(_))
    ));
    let owner: serde_json::Value = read(&owner_path(&path)).unwrap();
    assert_eq!(owner["pid"], std::process::id());
    assert_eq!(owner["operation"], "shared input insertion or collection");
    assert_eq!(fs::metadata(path).unwrap().len(), 0);
}

#[test]
fn stale_worktree_namespaces_are_pruned_without_removing_global_baselines() {
    let temporary = tempfile::tempdir().unwrap();
    let home = temporary.path().join("store");
    let live = Namespace::open(&home, &root(temporary.path(), "live"), "build").unwrap();
    let stale_root = root(temporary.path(), "stale");
    let stale = Namespace::open(&home, &stale_root, "run").unwrap();
    let obsolete = artifact(&stale.directory, "obsolete", "obsolete input");
    write(&stale.directory.join("prepared/work.json"), &obsolete).unwrap();
    let pinned = artifact_at(
        &home,
        &home.join("baseline-inputs"),
        "accepted",
        "accepted baseline input",
    );
    write(
        &home.join("baselines/work/accepted.json"),
        &json!({
            "reason": "Retain accepted inputs after deleting their source worktree",
            "recorded_at": "test",
            "history": [],
            "run": run("accepted-run", pinned.clone())
        }),
    )
    .unwrap();
    fs::remove_dir(stale_root).unwrap();
    let _live = reserve(&live.directory).unwrap();
    retention::prune(&live.directory).unwrap();
    assert!(!stale.directory.exists());
    assert!(live.directory.is_dir());
    assert!(home.join("baselines/work/accepted.json").is_file());
    assert_eq!(
        fs::read_to_string(pinned.directory.join("input")).unwrap(),
        "accepted baseline input"
    );
    assert_eq!(fs::read_dir(home.join("objects")).unwrap().count(), 1);
}

#[test]
fn an_unmounted_worktree_is_retained_until_its_shared_git_registration_disappears() {
    let temporary = tempfile::tempdir().unwrap();
    let home = temporary.path().join("store");
    let visible = Namespace::open(&home, &root(temporary.path(), "visible"), "build").unwrap();
    let hidden_root = root(temporary.path(), "hidden");
    let registration = root(temporary.path(), "common-git/worktrees/hidden");
    fs::write(hidden_root.join(".git"), "gitdir: ../common-git/worktrees/hidden\n").unwrap();
    let hidden = Namespace::open(&home, &hidden_root, "run").unwrap();
    let prepared = artifact(&hidden.directory, "retained", "another worktree input");
    write(&hidden.directory.join("prepared/work.json"), &prepared).unwrap();
    assert_eq!(
        registered_git_directory(&hidden.directory).unwrap(),
        Some(fs::canonicalize(&registration).unwrap())
    );
    fs::remove_dir_all(&hidden_root).unwrap();

    let _visible = reserve(&visible.directory).unwrap();
    retention::prune(&visible.directory).unwrap();
    assert!(hidden.directory.is_dir());
    assert!(prepared.directory.join("input").is_file());
    assert_eq!(fs::read_dir(home.join("objects")).unwrap().count(), 1);

    fs::remove_dir_all(registration).unwrap();
    retention::prune(&visible.directory).unwrap();
    assert!(!hidden.directory.exists());
    assert_eq!(fs::read_dir(home.join("objects")).unwrap().count(), 0);
}

#[test]
fn job_leases_are_scoped_to_the_exact_store_and_attempt() {
    let temporary = tempfile::tempdir().unwrap();
    let home = temporary.path().join("store");
    let lease = home.join("jobs/fixture-job.lock");
    assert_eq!(
        resolve_job_lease(&home, Some("fixture-job"), Some(lease.as_os_str())).unwrap(),
        Some(lease.clone())
    );
    assert!(
        resolve_job_lease(&home, Some("different-job"), Some(lease.as_os_str()))
            .unwrap()
            .is_none()
    );
    assert!(
        resolve_job_lease(
            &temporary.path().join("other"),
            Some("fixture-job"),
            Some(lease.as_os_str())
        )
        .unwrap()
        .is_none()
    );
    assert!(resolve_job_lease(&home, Some("../escape"), Some(lease.as_os_str())).is_err());
    assert!(resolve_job_lease(&home, None, Some(lease.as_os_str())).is_err());
}

#[cfg(unix)]
#[test]
fn ci_job_leases_preserve_idle_namespaces_and_release_them_despite_reused_roots() {
    for remove_lease in [false, true] {
        let temporary = tempfile::tempdir().unwrap();
        let home = temporary.path().join("store");
        let current = Namespace::open(&home, &root(temporary.path(), "current"), "build").unwrap();
        let reused_root = root(temporary.path(), "reused-ci-root");
        let job = Namespace::open(&home, &reused_root, "run").unwrap();
        let artifact = artifact(&job.directory, "prepared", "CI job input");
        write(&job.directory.join("prepared/work.json"), &artifact).unwrap();
        let lease = home.join("jobs/fixture-job.lock");
        let file = open_lock(&lease).unwrap();
        fs::write(&lease, b"supervisor owns this job lease").unwrap();
        let held = FileLock::try_lock(file).unwrap();
        let path = job.directory.join("namespace.json");
        let mut metadata: Metadata = read(&path).unwrap();
        metadata.job_lease = resolve_job_lease(&home, Some("fixture-job"), Some(lease.as_os_str())).unwrap();
        write(&path, &metadata).unwrap();

        let _current = reserve(&current.directory).unwrap();
        retention::prune(&current.directory).unwrap();
        assert!(job.directory.is_dir());
        assert!(artifact.directory.join("input").is_file());
        assert_eq!(fs::read(&lease).unwrap(), b"supervisor owns this job lease");

        let active = reserve(&job.directory).unwrap();
        drop(held);
        if remove_lease {
            fs::remove_file(&lease).unwrap();
        }
        retention::prune(&current.directory).unwrap();
        assert!(job.directory.is_dir());
        drop(active);
        retention::prune(&current.directory).unwrap();
        assert!(reused_root.is_dir());
        assert!(!job.directory.exists());
        assert_eq!(fs::read_dir(home.join("objects")).unwrap().count(), 0);
    }
}

#[cfg(unix)]
#[test]
fn git_directory_reports_non_not_found_marker_errors() {
    let temporary = tempfile::tempdir().unwrap();
    let marker_parent = temporary.path().join("not-a-directory");
    fs::write(&marker_parent, "file").unwrap();
    let error = git_directory(&marker_parent).unwrap_err();
    assert!(error.contains("inspect worktree Git marker"), "{error}");
}
