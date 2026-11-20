use std::{
    fs::{File, OpenOptions},
    io::Read,
    path::Path,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use acacia_file_lock::FileLock;

use super::{ProcessRunErrorKind, check_cancellation, lock_file, run_captured};

fn open(path: &Path) -> File {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .unwrap()
}

#[test]
fn a_cross_process_lock_wait_uses_the_same_cancel_and_deadline_contract_as_commands() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("publication.lock");
    let ready = directory.path().join("holder-ready");
    let cancellation = Arc::new(AtomicBool::new(false));
    let cancel_child = Arc::clone(&cancellation);
    std::thread::scope(|scope| {
        let child = scope.spawn(|| {
            let mut command = Command::new(std::env::current_exe().unwrap());
            command
                .args([
                    "--exact",
                    "command::lock_tests::lock_holder",
                    "--ignored",
                    "--nocapture",
                ])
                .env("ACACIA_TEST_BUILD_LOCK", &path)
                .env("ACACIA_TEST_BUILD_LOCK_READY", &ready);
            run_captured(
                &mut command,
                "lock holder",
                Some(Instant::now() + Duration::from_secs(5)),
                &|| cancel_child.load(Ordering::Acquire),
            )
        });
        let ready_deadline = Instant::now() + Duration::from_secs(3);
        while !ready.exists() {
            assert!(Instant::now() < ready_deadline, "lock holder did not start");
            std::thread::sleep(Duration::from_millis(10));
        }
        let failure = lock_file(
            open(&path),
            "publish image",
            Some(Instant::now() + Duration::from_millis(50)),
            &|| false,
        )
        .unwrap_err();
        assert_eq!(failure.kind, ProcessRunErrorKind::Deadline);
        assert!(failure.cleanup_complete);
        assert!(failure.stdout.is_empty() && failure.stderr.is_empty());
        let cancellation_deadline = Instant::now() + Duration::from_millis(50);
        let failure = lock_file(open(&path), "publish image", None, &|| {
            Instant::now() >= cancellation_deadline
        })
        .unwrap_err();
        assert_eq!(failure.kind, ProcessRunErrorKind::Canceled);
        assert!(failure.to_string().contains("publish image"));
        cancellation.store(true, Ordering::Release);
        let failure = child.join().unwrap().unwrap_err();
        assert_eq!(failure.kind, ProcessRunErrorKind::Canceled);
        assert!(failure.cleanup_complete, "{failure}");
        let lock = lock_file(
            open(&path),
            "publish after cleanup",
            Some(Instant::now() + Duration::from_secs(1)),
            &|| false,
        )
        .unwrap();
        // Windows byte-range locks also exclude reads through another handle.
        let mut contents = String::new();
        lock.file().read_to_string(&mut contents).unwrap();
        assert_eq!(contents, "holder data");
    });
}

#[test]
fn a_released_lock_can_be_acquired_by_an_existing_waiter_without_reopening_it() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("build.lock");
    let held = FileLock::lock(open(&path)).unwrap();
    let ready = Arc::new(AtomicBool::new(false));
    let entered = Arc::clone(&ready);
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| {
            let file = open(&path);
            entered.store(true, Ordering::Release);
            lock_file(
                file,
                "waiting build",
                Some(Instant::now() + Duration::from_secs(2)),
                &|| false,
            )
            .unwrap()
        });
        let deadline = Instant::now() + Duration::from_secs(1);
        while !ready.load(Ordering::Acquire) {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        drop(held);
        drop(waiting.join().unwrap());
    });
}

#[test]
fn cancellation_is_classified_before_an_available_lock_or_expired_deadline() {
    let file = tempfile::tempfile().unwrap();
    let failure = lock_file(file, "canceled build", Some(Instant::now()), &|| true).unwrap_err();
    assert_eq!(failure.kind, ProcessRunErrorKind::Canceled);
    let failure = check_cancellation("expired build", Some(Instant::now()), &|| false).unwrap_err();
    assert_eq!(failure.kind, ProcessRunErrorKind::Deadline);
    check_cancellation("ordinary build", None, &|| false).unwrap();
}

#[test]
#[ignore = "private child entry exercised by the cross-process lock test"]
fn lock_holder() {
    use std::io::Write;
    let path = std::env::var_os("ACACIA_TEST_BUILD_LOCK").expect("parent supplies lock");
    let lock = FileLock::lock(open(Path::new(&path))).unwrap();
    lock.file().write_all(b"holder data").unwrap();
    std::fs::write(
        std::env::var_os("ACACIA_TEST_BUILD_LOCK_READY").unwrap(),
        b"ready",
    )
    .unwrap();
    std::thread::sleep(Duration::from_secs(30));
}
