use super::*;
use crate::control::PackageControl;
use acacia_process_supervisor::ProcessRunErrorKind;
use std::{
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

#[test]
fn failed_revision_keeps_the_published_readonly_checkout() {
    let dir = tempfile::tempdir().unwrap();
    let (bare, sha) = create_bare_fixture(dir.path());
    let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();
    let checkout = Checkout::new(dir.path());
    let published = checkout
        .checkout(&cache, "test-pkg", bare.to_str().unwrap(), &sha)
        .unwrap();
    assert!(
        checkout
            .checkout(
                &cache,
                "test-pkg",
                bare.to_str().unwrap(),
                "missing-revision"
            )
            .is_err()
    );
    assert!(checkout.verify("test-pkg", &sha));
    assert_eq!(
        std::fs::read_to_string(published.join("assets/test.txt")).unwrap(),
        "hello"
    );
    assert!(
        std::fs::metadata(published.join("assets/test.txt"))
            .unwrap()
            .permissions()
            .readonly()
    );
    assert_eq!(
        std::fs::read_dir(checkout.packages_dir()).unwrap().count(),
        2
    );
}

#[test]
fn checkout_lock_and_idempotent_path_honor_cancellation() {
    let dir = tempfile::tempdir().unwrap();
    let checkout = Checkout::new(dir.path());
    let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();
    let _held = cache.control.lock(&checkout.lock_path("test-pkg")).unwrap();
    for canceled in [false, true] {
        let controlled = GitCache::with_dir(cache.cache_dir().into())
            .unwrap()
            .with_control(PackageControl {
                deadline: Some(Instant::now() + Duration::from_millis(50)),
                cancellation: Some(Arc::new(AtomicBool::new(canceled))),
            });
        let PkgError::Process(error) = checkout
            .checkout(&controlled, "test-pkg", "unused", "unused")
            .unwrap_err()
        else {
            panic!("lost control failure")
        };
        assert_eq!(
            error.kind,
            if canceled {
                ProcessRunErrorKind::Canceled
            } else {
                ProcessRunErrorKind::Deadline
            }
        );
        assert!(error.cleanup_complete);
        assert!(!checkout.checkout_dir("test-pkg").exists());
    }
    drop(_held);
    let (bare, sha) = create_bare_fixture(dir.path());
    checkout
        .checkout(&cache, "test-pkg", bare.to_str().unwrap(), &sha)
        .unwrap();
    let canceled = cache.with_control(PackageControl {
        cancellation: Some(Arc::new(AtomicBool::new(true))),
        ..Default::default()
    });
    assert!(
        matches!(checkout.checkout(&canceled, "test-pkg", bare.to_str().unwrap(), &sha), Err(PkgError::Process(error)) if error.kind == ProcessRunErrorKind::Canceled)
    );
    assert!(checkout.verify("test-pkg", &sha));
}

#[test]
fn archives_larger_than_diagnostic_capture_limit_are_extracted_in_full() {
    let dir = tempfile::tempdir().unwrap();
    let (bare, _) = create_bare_fixture(dir.path());
    let work = dir.path().join("work-repo");
    let bytes = vec![42_u8; acacia_process_supervisor::MAX_CAPTURE_BYTES_PER_STREAM + 1024];
    std::fs::write(work.join("assets/large.bin"), &bytes).unwrap();
    run_git(&work, &["add", "."]);
    run_git(&work, &["commit", "-m", "large package asset"]);
    run_git(
        &bare,
        &["fetch", work.to_str().unwrap(), "HEAD:refs/heads/large"],
    );
    let sha = run_git(&bare, &["rev-parse", "large"]);
    let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();
    let checkout = Checkout::new(dir.path());
    let published = checkout
        .checkout(&cache, "test-pkg", bare.to_str().unwrap(), &sha)
        .unwrap();
    assert_eq!(
        std::fs::read(published.join("assets/large.bin")).unwrap(),
        bytes
    );
}

#[test]
fn replacement_publishes_new_revision_and_removes_staging_backup() {
    let dir = tempfile::tempdir().unwrap();
    let (bare, first) = create_bare_fixture(dir.path());
    let cache = GitCache::with_dir(dir.path().join("cache")).unwrap();
    let checkout = Checkout::new(dir.path());
    checkout
        .checkout(&cache, "test-pkg", bare.to_str().unwrap(), &first)
        .unwrap();
    let work = dir.path().join("work-repo");
    std::fs::write(work.join("assets/test.txt"), "replacement").unwrap();
    run_git(&work, &["add", "."]);
    run_git(&work, &["commit", "-m", "replace asset"]);
    run_git(
        &bare,
        &[
            "fetch",
            work.to_str().unwrap(),
            "HEAD:refs/heads/replacement",
        ],
    );
    let second = run_git(&bare, &["rev-parse", "replacement"]);
    run_git(&bare, &["tag", "v2.0.0", &second]);
    let published = checkout
        .checkout(&cache, "test-pkg", bare.to_str().unwrap(), &second)
        .unwrap();
    assert!(checkout.verify("test-pkg", &second));
    assert_eq!(
        std::fs::read_to_string(published.join("assets/test.txt")).unwrap(),
        "replacement"
    );
    assert_eq!(
        std::fs::read_dir(checkout.packages_dir()).unwrap().count(),
        2
    );
}
