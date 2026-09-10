use super::*;
use acacia_process_supervisor::{ProcessRunError, ProcessRunErrorKind};
use std::{
    os::unix::fs::PermissionsExt,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

fn process_error(error: PkgError, kind: ProcessRunErrorKind) -> ProcessRunError {
    let PkgError::Process(error) = error else {
        panic!("lost package process failure: {error}")
    };
    assert_eq!(error.kind, kind);
    assert!(error.cleanup_complete, "{error}");
    error
}

#[test]
fn canceled_resolution_does_not_create_the_cache() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("missing");
    let cache = GitCache::with_dir(path.clone())
        .unwrap()
        .with_control(PackageControl {
            cancellation: Some(Arc::new(AtomicBool::new(true))),
            ..Default::default()
        });
    process_error(
        cache.list_tags("test-pkg", "unused").unwrap_err(),
        ProcessRunErrorKind::Canceled,
    );
    assert!(!path.exists());
}

#[test]
fn package_cache_lock_wait_obeys_the_original_budget() {
    let dir = tempfile::tempdir().unwrap();
    let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();
    let path = cache.repo_dir("test-pkg", "unused").with_extension("lock");
    let _held = cache.control.lock(&path).unwrap();
    for canceled in [false, true] {
        let signal = Arc::new(AtomicBool::new(false));
        let trigger = Arc::clone(&signal);
        let thread = std::thread::spawn(move || {
            if canceled {
                std::thread::sleep(Duration::from_millis(50));
                trigger.store(true, Ordering::Release);
            }
        });
        let controlled = GitCache::with_dir(cache.cache_dir().into())
            .unwrap()
            .with_control(PackageControl {
                deadline: Some(
                    Instant::now() + Duration::from_millis(if canceled { 1000 } else { 50 }),
                ),
                cancellation: Some(signal),
            });
        process_error(
            controlled.ensure_cloned("test-pkg", "unused").unwrap_err(),
            if canceled {
                ProcessRunErrorKind::Canceled
            } else {
                ProcessRunErrorKind::Deadline
            },
        );
        thread.join().unwrap();
    }
}

#[test]
fn interrupted_fetch_reaps_transport_and_preserves_cached_revision() {
    let dir = tempfile::tempdir().unwrap();
    let bare = create_bare_fixture(dir.path());
    let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();
    let url = bare.to_str().unwrap();
    let cloned = cache.ensure_cloned("test-pkg", url).unwrap();
    let expected = run_git(
        &cloned,
        &["-c", "safe.bareRepository=all", "rev-parse", "HEAD"],
    );
    let ssh = dir.path().join("stalled-ssh");
    std::fs::write(
        &ssh,
        "#!/bin/sh\necho $$ > \"$0.pid\"\nsleep 30 &\necho $! > \"$0.child\"\nwait\n",
    )
    .unwrap();
    std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
    run_git(
        &cloned,
        &[
            "-c",
            "safe.bareRepository=all",
            "config",
            "core.sshCommand",
            ssh.to_str().unwrap(),
        ],
    );
    run_git(
        &cloned,
        &[
            "-c",
            "safe.bareRepository=all",
            "config",
            "remote.origin.url",
            "ssh://unused.invalid/package",
        ],
    );
    for canceled in [false, true] {
        let marker = ssh.with_extension("child");
        let _ = std::fs::remove_file(&marker);
        let signal = Arc::new(AtomicBool::new(false));
        let trigger = Arc::clone(&signal);
        let thread = std::thread::spawn(move || {
            if canceled {
                let deadline = Instant::now() + Duration::from_secs(5);
                while !marker.exists() && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert!(marker.exists(), "git transport never started");
                trigger.store(true, Ordering::Release);
            }
        });
        let controlled = GitCache::with_dir(cache.cache_dir().into())
            .unwrap()
            .with_control(PackageControl {
                deadline: Some(
                    Instant::now() + Duration::from_millis(if canceled { 5000 } else { 2000 }),
                ),
                cancellation: Some(signal),
            });
        let failure = process_error(
            controlled.ensure_cloned("test-pkg", url).unwrap_err(),
            if canceled {
                ProcessRunErrorKind::Canceled
            } else {
                ProcessRunErrorKind::Deadline
            },
        );
        thread.join().unwrap();
        for extension in ["pid", "child"] {
            let pid = std::fs::read_to_string(ssh.with_extension(extension))
                .unwrap_or_else(|error| panic!("transport marker {extension}: {error}; {failure}"));
            assert!(
                !Command::new("kill")
                    .args(["-0", pid.trim()])
                    .output()
                    .unwrap()
                    .status
                    .success(),
                "transport process {pid} survived"
            );
        }
        assert_eq!(
            run_git(
                &cloned,
                &["-c", "safe.bareRepository=all", "rev-parse", "HEAD"]
            ),
            expected
        );
    }
}

#[test]
fn failed_clone_does_not_publish_a_partial_cache() {
    let dir = tempfile::tempdir().unwrap();
    let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();
    let missing = dir.path().join("missing.git");
    let url = missing.to_str().unwrap();
    assert!(cache.ensure_cloned("test-pkg", url).is_err());
    assert!(!cache.repo_dir("test-pkg", url).exists());
    assert!(std::fs::read_dir(cache.cache_dir())
        .unwrap()
        .all(|entry| entry
            .unwrap()
            .path()
            .extension()
            .is_some_and(|extension| extension == "lock")));
}
