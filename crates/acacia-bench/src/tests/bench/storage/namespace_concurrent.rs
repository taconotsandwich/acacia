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
