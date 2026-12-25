//! A package's mutation run holds a shared lock on its baseline's build
//! folders from before the baseline starts until the run ends: run-steps'
//! remover leaves them while the mutants run, the mutated tests find the
//! fixtures in them, and they are freed once the run ends, however it ends.

use std::{
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

use super::*;

/// A package run whose plan names a build folder with a fixture in it.
struct Folder {
    root: Repository,
    folder: PathBuf,
    plan: String,
}

fn folder() -> Folder {
    let root = repository();
    let folder = root
        .path()
        .canonicalize()
        .unwrap()
        .join("target/acacia-dev/baseline-fixtures");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("artifact"), "built by the baseline").unwrap();
    let plan = format!(
        concat!(
            r#"{{"steps":[{{"id":"breadth.mutation-diff-fixture","env":{{}},"#,
            r#""folders":["{0}"]}}],"left_out":[]}}"#
        ),
        folder.display()
    );
    Folder { root, folder, plan }
}

impl Folder {
    fn command(&self, args: &[&str]) -> Command {
        let mut command = fake_tools_command(&self.root, args, &self.plan, 0, true);
        command.env("MUTATION_FREE_FOLDER", &self.folder);
        command
    }

    fn lock(&self) -> PathBuf {
        let mut lock = self.folder.as_os_str().to_owned();
        lock.push(".lock");
        PathBuf::from(lock)
    }

    /// Whether the folder's lock comes free. run-steps' queued remover holds
    /// it while it removes the folder and until it exits, a moment after the
    /// folder is gone; a holder the run left behind keeps it past the wait.
    fn lock_is_free(&self) -> bool {
        Command::new("flock")
            .args(["--exclusive", "--wait", "30"])
            .arg(self.lock())
            .arg("true")
            .status()
            .unwrap()
            .success()
    }

    fn is_freed(&self) -> bool {
        let deadline = Instant::now() + Duration::from_secs(30);
        while self.folder.exists() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(50));
        }
        !self.folder.exists()
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.root.path().join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
    }
}

#[test]
fn a_passing_run_judges_its_mutants_with_the_baseline_fixtures_then_frees_them() {
    let run = folder();
    let root = run.root.path();
    fs::write(root.join("outcomes.json"), report([3, 0, 0, 0], &[])).unwrap();
    fs::write(root.join("exit-status"), "0").unwrap();
    let output = run.command(&["package", "mutation-diff-fixture"]).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(run.read("lock-in-baseline"), "held", "the baseline started unlocked");
    assert_eq!(run.read("lock-in-mutants"), "held");
    assert_eq!(run.read("fixture-link").trim(), run.folder.to_str().unwrap());
    assert_eq!(run.read("fixture-content"), "built by the baseline");
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("run-steps: build folder is held"),
        "the baseline's free did not meet the lock"
    );
    assert!(run.is_freed(), "the folder outlived the run");
    assert!(run.lock_is_free(), "the run kept its lock");
}

#[test]
fn a_failing_run_frees_the_fixtures_too() {
    let run = folder();
    let output = run.command(&["package", "mutation-diff-fixture"]).output().unwrap();
    assert_failed_with("failing cargo mutants", &output, "cargo mutants failed");
    assert_eq!(run.read("lock-in-mutants"), "held");
    assert_eq!(run.read("fixture-content"), "built by the baseline");
    assert!(run.is_freed(), "the folder outlived the failed run");
    assert!(run.lock_is_free());
}

#[test]
fn a_run_killed_while_mutants_run_frees_the_fixtures() {
    let run = folder();
    let root = run.root.path();
    fs::write(root.join("hang"), "").unwrap();
    let mut child = run.command(&["package", "mutation-diff-fixture"]).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while !root.join("hung").exists() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
    let mutants = run.read("hung");
    thread::sleep(Duration::from_millis(500));
    assert!(
        run.folder.join("artifact").exists(),
        "the folder went while the mutants ran"
    );
    child.kill().unwrap();
    child.wait().unwrap();
    Command::new("kill").args(["-KILL", mutants.trim()]).status().unwrap();
    assert!(run.is_freed(), "the folder outlived the killed run");
    assert!(run.lock_is_free(), "the run kept its lock");
}

#[test]
fn a_killed_run_leaves_no_temporary_copy_in_tmpdir() {
    let outer = tempfile::tempdir().unwrap();
    let tmpdir = outer.path().join("tmpdir");
    fs::create_dir(&tmpdir).unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "mutants::fixtures::a_run_killed_while_mutants_run_frees_the_fixtures",
            "--nocapture",
        ])
        .env("TMPDIR", &tmpdir)
        .env("TEMP", &tmpdir)
        .env("TMP", &tmpdir)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed;"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut left: Vec<_> = fs::read_dir(&tmpdir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    left.sort();
    assert!(
        left.is_empty(),
        "temporary feature-coverage workspace outlived the test in {}: {left:?}",
        tmpdir.display()
    );
}

/// A run whose one step builds in `target`, a directory of the checkout, with
/// the import worker staged beside the test executables there and in the
/// default `target`.
fn staged_run(target: &str) -> Folder {
    let mut run = folder();
    let root = run.root.path().canonicalize().unwrap();
    run.plan = format!(
        concat!(
            r#"{{"steps":[{{"id":"breadth.mutation-diff-fixture","#,
            r#""env":{{"CARGO_TARGET_DIR":"{0}"}},"folders":["{1}"]}}],"left_out":[]}}"#
        ),
        target,
        run.folder.display()
    );
    for directory in [root.join(target), root.join("target")] {
        let deps = directory.join("debug/deps");
        fs::create_dir_all(&deps).unwrap();
        fs::write(deps.join("acacia-import-worker"), directory.display().to_string()).unwrap();
    }
    fs::write(root.join("outcomes.json"), report([3, 0, 0, 0], &[])).unwrap();
    fs::write(root.join("exit-status"), "0").unwrap();
    run
}

#[test]
fn the_staged_worker_comes_from_the_target_directory_the_steps_name() {
    let run = staged_run("coverage-target");
    let output = run.command(&["package", "mutation-diff-fixture"]).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let expected = run
        .root
        .path()
        .canonicalize()
        .unwrap()
        .join("coverage-target/debug/deps");
    assert_eq!(
        run.read("staged-link").trim(),
        expected.join("acacia-import-worker").to_str().unwrap()
    );
}

#[test]
fn the_staged_worker_comes_from_the_inherited_target_directory_when_the_steps_name_none() {
    let run = staged_run("unused");
    let root = run.root.path().canonicalize().unwrap();
    let plan = run
        .plan
        .replace(r#""env":{"CARGO_TARGET_DIR":"unused"}"#, r#""env":{}"#);
    let mut command = fake_tools_command(&run.root, &["package", "mutation-diff-fixture"], &plan, 0, true);
    command.env("CARGO_TARGET_DIR", "unused");
    let output = command.output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let expected = root.join("unused/debug/deps/acacia-import-worker");
    assert_eq!(run.read("staged-link").trim(), expected.to_str().unwrap());
}
