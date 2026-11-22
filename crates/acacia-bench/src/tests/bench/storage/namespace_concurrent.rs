use super::*;
use std::{sync::mpsc, thread, time::Duration};

#[test]
fn another_worktree_can_build_and_prune_while_a_run_owns_unpublished_inputs() {
    let temporary = tempfile::tempdir().unwrap();
    let home = temporary.path().join("store");
    let running = Namespace::open(&home, &root(temporary.path(), "running"), "run").unwrap();
    let building = Namespace::open(&home, &root(temporary.path(), "building"), "build").unwrap();
    let running_home = running.directory.clone();
    let building_home = building.directory.clone();
    let (started, ready) = mpsc::channel();
    let (release, resume) = mpsc::channel();
    let runner = thread::spawn(move || {
        let _run = reserve(&running_home).unwrap();
        let completed = artifact(&running_home, "completed", "completed run input");
        write(
            &running_home.join("runs/shared-set.json"),
            &run("completed-run", completed),
        )
        .unwrap();
        let unpublished = artifact(&running_home, "unpublished", "active unpublished input");
        fs::create_dir_all(running_home.join("workspaces/active")).unwrap();
        fs::create_dir_all(running_home.join("raw/active-run")).unwrap();
        started.send(()).unwrap();
        resume.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(unpublished.directory.join("input").is_file());
        assert!(running_home.join("workspaces/active").is_dir());
        assert!(running_home.join("raw/active-run").is_dir());
    });
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    let (finished, done) = mpsc::channel();
    let builder = thread::spawn(move || {
        let _build = reserve(&building_home).unwrap();
        let built = artifact(&building_home, "built", "other worktree build input");
        write(&building_home.join("prepared/shared-set.json"), &built).unwrap();
        let result = retention::prune(&building_home);
        finished.send(result.clone()).unwrap();
        result
    });
    let progressed = done.recv_timeout(Duration::from_secs(5));
    release.send(()).unwrap();
    runner.join().unwrap();
    builder.join().unwrap().unwrap();
    progressed
        .expect("another namespace's build must finish while the run remains active")
        .unwrap();
    assert!(running.directory.join("runs/shared-set.json").is_file());
    assert!(!running.directory.join("prepared/shared-set.json").exists());
    assert!(
        building
            .directory
            .join("prepared/shared-set.json")
            .is_file()
    );
    assert!(!building.directory.join("runs/shared-set.json").exists());
    assert!(
        running
            .directory
            .join("artifacts/completed/input")
            .is_file()
    );
    assert!(
        running
            .directory
            .join("artifacts/unpublished/input")
            .is_file()
    );
    assert!(building.directory.join("artifacts/built/input").is_file());
    assert_eq!(fs::read_dir(home.join("objects")).unwrap().count(), 3);

    let _build = reserve(&building.directory).unwrap();
    retention::prune(&building.directory).unwrap();
    assert!(
        running
            .directory
            .join("artifacts/completed/input")
            .is_file()
    );
    assert!(!running.directory.join("artifacts/unpublished").exists());
    assert!(building.directory.join("artifacts/built/input").is_file());
    assert_eq!(fs::read_dir(home.join("objects")).unwrap().count(), 2);
}

#[cfg(unix)]
#[test]
fn sigkill_releases_a_job_lease_even_when_its_file_remains() {
    use std::{
        io::{BufRead, BufReader, Write},
        os::unix::process::ExitStatusExt,
        process::{Child, Command, Stdio},
    };
    const CHILD: &str = "ACACIA_TEST_SIGKILL_LEASE_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let home = PathBuf::from(std::env::var_os("ACACIA_TEST_SIGKILL_STORE").unwrap());
        let source = PathBuf::from(std::env::var_os("ACACIA_TEST_SIGKILL_SOURCE").unwrap());
        let lease = PathBuf::from(std::env::var_os("ACACIA_BENCH_JOB_LEASE").unwrap());
        let _lease = FileLock::try_lock(open_lock(&lease).unwrap()).unwrap();
        let job = Namespace::open(&home, &source, "run").unwrap();
        let input = artifact(&job.directory, "prepared", "killed CI job input");
        write(&job.directory.join("prepared/work.json"), &input).unwrap();
        println!("LEASE_READY");
        std::io::stdout().flush().unwrap();
        loop {
            thread::park_timeout(Duration::from_secs(60));
        }
    }

    struct OwnedChild(Child);
    impl Drop for OwnedChild {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    let temporary = tempfile::tempdir().unwrap();
    let home = temporary.path().join("store");
    let current = Namespace::open(&home, &root(temporary.path(), "current"), "build").unwrap();
    let reused = root(temporary.path(), "reused-ci-source");
    let attempt = "sigkill-job";
    let lease = home.join("jobs").join(format!("{attempt}.lock"));
    let test_name = format!(
        "{}::sigkill_releases_a_job_lease_even_when_its_file_remains",
        module_path!().split_once("::").unwrap().1
    );
    let mut child = OwnedChild(
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &test_name, "--nocapture"])
            .env(CHILD, "1")
            .env("ACACIA_TEST_SIGKILL_STORE", &home)
            .env("ACACIA_TEST_SIGKILL_SOURCE", &reused)
            .env("ACACIA_ATTEMPT", attempt)
            .env("ACACIA_BENCH_JOB_LEASE", &lease)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap(),
    );
    let output = child.0.stdout.take().unwrap();
    let (sent, ready) = mpsc::channel();
    let reader = thread::spawn(move || {
        let found = BufReader::new(output)
            .lines()
            .any(|line| line.is_ok_and(|line| line.contains("LEASE_READY")));
        let _ = sent.send(found);
    });
    assert!(ready.recv_timeout(Duration::from_secs(30)).unwrap());
    reader.join().unwrap();

    let directory = home.join("namespaces").join(key(&reused, Some(attempt)));
    let _current = reserve(&current.directory).unwrap();
    retention::prune(&current.directory).unwrap();
    assert!(directory.join("artifacts/prepared/input").is_file());
    assert!(lease.is_file());

    child.0.kill().unwrap();
    let status = child.0.wait().unwrap();
    assert_eq!(status.signal(), Some(9));
    assert!(lease.is_file());
    retention::prune(&current.directory).unwrap();
    assert!(!directory.exists());
    assert!(reused.is_dir());
}
