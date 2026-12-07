use super::*;
use std::fs;

const SOURCE: &str =
    "pub fn answer() -> bool { true }\n#[cfg(test)] mod tests { #[test] fn works() { assert!(super::answer()); } }\n";

/// A git checkout at `root` of one package whose one test catches its one
/// mutant; returns its lockfile.
fn mutable_checkout(root: &Path) -> Vec<u8> {
    fs::create_dir(root.join("src")).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = 'snapshot-mutants'\nversion = '0.1.0'\nedition = '2021'\n[workspace]\n",
    )
    .unwrap();
    fs::write(root.join("src/lib.rs"), SOURCE).unwrap();
    fs::write(root.join(".gitignore"), "target/\n").unwrap();
    fs::write(
        root.join("mutants.toml"),
        "gitignore = true\nadditional_cargo_args = ['--locked', '--offline']\n",
    )
    .unwrap();
    for args in [vec!["init", "--quiet"], vec!["add", "."]] {
        assert!(
            Command::new("git")
                .args(args)
                .current_dir(root)
                .env_remove("GIT_DIR")
                .env_remove("GIT_WORK_TREE")
                .env_remove("GIT_INDEX_FILE")
                .status()
                .unwrap()
                .success()
        );
    }
    assert!(
        Command::new("cargo")
            .args(["generate-lockfile", "--offline"])
            .current_dir(root)
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new("git")
            .args(["add", "Cargo.lock"])
            .current_dir(root)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .status()
            .unwrap()
            .success()
    );
    fs::read(root.join("Cargo.lock")).unwrap()
}

#[test]
fn a_first_run_reports_to_a_folder_whose_parents_it_creates() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path();
    let copies = tempfile::tempdir().unwrap();
    mutable_checkout(root);
    assert!(
        !root.join("target/mutants").exists(),
        "the checkout has a mutation run behind it"
    );
    // A diff run reports each package to its own folder under `diff`.
    let output = root.join("target/mutants/diff/snapshot-mutants");
    let mut command = cargo_subcommand_command("mutants");
    let scratch = Scratch::prepare(root, copies.path()).unwrap();
    configure_mutants(&mut command, &scratch, &output).unwrap();
    command.args(["--package", "snapshot-mutants", "--file", "src/lib.rs", "--no-shuffle"]);
    let run = command.output().unwrap();
    assert!(
        run.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    let outcomes: serde_json::Value =
        serde_json::from_slice(&fs::read(output.join("mutants.out/outcomes.json")).unwrap()).unwrap();
    assert_eq!(outcomes["caught"], 1);
}

#[test]
fn mutation_edits_stay_in_a_prepared_snapshot_and_reports_reach_the_caller() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path();
    // The throwaway checkout's copies go under a root the test owns.
    let copies = tempfile::tempdir().unwrap();
    let lock = mutable_checkout(root);

    // A build left by an earlier run never reaches this one's tests.
    let build = root.canonicalize().unwrap().join("target/mutants/build");
    fs::create_dir_all(&build).unwrap();
    fs::write(build.join("stale"), "").unwrap();
    let mut command = cargo_subcommand_command("mutants");
    let scratch = Scratch::prepare(root, copies.path()).unwrap();
    assert!(!build.exists(), "an earlier mutation build survived into a new run");
    configure_mutants(&mut command, &scratch, &root.join("target/mutants")).unwrap();
    let copied = command.get_current_dir().unwrap().to_path_buf();
    assert_ne!(copied.canonicalize().unwrap(), root.canonicalize().unwrap());
    assert!(!copied.join(".git").exists());
    // The copy may sit in memory; the build goes to the checkout's target.
    let target = command
        .get_envs()
        .find(|(name, _)| *name == "CARGO_TARGET_DIR")
        .and_then(|(_, value)| value);
    assert_eq!(target, Some(build.as_os_str()));
    command.args(["--package", "snapshot-mutants", "--file", "src/lib.rs", "--no-shuffle"]);
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(build.join("debug").is_dir(), "the run built elsewhere");
    scratch.snapshot.require_lockfile().unwrap();
    drop(scratch);
    assert!(!copied.exists());
    assert!(!build.exists(), "the mutation build survived its run");
    assert_eq!(fs::read_to_string(root.join("src/lib.rs")).unwrap(), SOURCE);
    assert_eq!(fs::read(root.join("Cargo.lock")).unwrap(), lock);
    let outcomes: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("target/mutants/mutants.out/outcomes.json")).unwrap()).unwrap();
    assert_eq!(outcomes["caught"], 1);
    assert_eq!(outcomes["total_mutants"], 1);

    // An aborted mutation command must discard its changed source and its
    // partial build as well.
    let aborted;
    {
        let mut command = cargo_subcommand_command("mutants");
        let scratch = Scratch::prepare(root, copies.path()).unwrap();
        configure_mutants(&mut command, &scratch, &root.join("target/mutants")).unwrap();
        aborted = command.get_current_dir().unwrap().to_path_buf();
        fs::write(aborted.join("src/lib.rs"), "pub fn answer() -> bool { false }").unwrap();
        fs::create_dir_all(build.join("debug")).unwrap();
    }
    assert!(!aborted.exists());
    assert!(!build.exists(), "an aborted run's mutation build survived");
    assert_eq!(fs::read_to_string(root.join("src/lib.rs")).unwrap(), SOURCE);

    // An ordinary check of the next copy must use original code even though
    // its restored source mtimes precede the last mutant's compilation. A
    // feature check keeps its copy, keyed by the checkout's path; this
    // temporary checkout's goes with the test.
    let snapshot = crate::cargo_hack::SourceSnapshot::prepare(root, copies.path(), 1, Command::output)
        .unwrap()
        .discard_on_drop();
    let mut baseline = Command::new("cargo");
    snapshot.configure(&mut baseline);
    let checked = baseline.get_current_dir().unwrap().to_path_buf();
    let output = baseline
        .args(["test", "--lib", "--locked", "--offline"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    snapshot.finish(true).unwrap();
    assert!(!checked.exists(), "the test's source copy outlived it");
}

/// A checkout whose one test reads a fixture from the checkout's own
/// `target/acacia-dev/baseline-fixtures`, which no tracked file holds.
fn fixture_checkout(root: &Path) -> PathBuf {
    mutable_checkout(root);
    fs::write(
        root.join("src/lib.rs"),
        "pub fn answer() -> bool { true }\n#[cfg(test)] mod tests { #[test] fn works() {\n\
         let fixture = concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/target/acacia-dev/baseline-fixtures/artifact\");\n\
         assert_eq!(std::fs::read_to_string(fixture).unwrap(), \"built\");\n\
         assert!(super::answer()); } }\n",
    )
    .unwrap();
    let folder = root.canonicalize().unwrap().join("target/acacia-dev/baseline-fixtures");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("artifact"), "built").unwrap();
    folder
}

fn run_mutants(scratch: &Scratch, output: &Path) -> std::process::Output {
    let mut command = cargo_subcommand_command("mutants");
    configure_mutants(&mut command, scratch, output).unwrap();
    command.args(["--package", "snapshot-mutants", "--file", "src/lib.rs", "--no-shuffle"]);
    command.output().unwrap()
}

#[test]
fn a_mutated_test_finds_the_fixture_of_a_linked_build_folder_and_the_link_goes_with_the_run() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path();
    let copies = tempfile::tempdir().unwrap();
    let folder = fixture_checkout(root);
    let output = root.join("target/mutants");

    // cargo-mutants' own baseline runs the unmutated test first: it needs the
    // fixture, which the copy lacks.
    {
        let scratch = Scratch::prepare(root, copies.path()).unwrap();
        let run = run_mutants(&scratch, &output);
        assert!(!run.status.success(), "the test passed without its fixture");
    }

    let scratch = Scratch::prepare(root, copies.path()).unwrap();
    let links = scratch
        .link_folders(&BTreeSet::from([folder.join("inner"), folder.clone()]))
        .unwrap();
    let link = scratch.snapshot.source().join("target/acacia-dev/baseline-fixtures");
    assert_eq!(fs::read_link(&link).unwrap(), folder);
    assert!(
        !folder.join("inner").exists() && fs::symlink_metadata(link.join("inner")).is_err(),
        "a folder that is absent was linked"
    );
    let run = run_mutants(&scratch, &output);
    assert!(
        run.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    drop(links);
    assert!(fs::symlink_metadata(&link).is_err(), "the link outlived its guard");
    assert_eq!(
        fs::read_to_string(folder.join("artifact")).unwrap(),
        "built",
        "removing the link removed the checkout's folder"
    );
}

#[test]
fn a_build_folder_the_copy_already_holds_is_refused() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path();
    let copies = tempfile::tempdir().unwrap();
    let folder = fixture_checkout(root);
    let scratch = Scratch::prepare(root, copies.path()).unwrap();
    let held = scratch.snapshot.source().join("target/acacia-dev/baseline-fixtures");
    fs::create_dir_all(&held).unwrap();
    let error = scratch
        .link_folders(&BTreeSet::from([folder]))
        .err()
        .expect("a link over a real folder");
    assert!(error.contains("is also in the mutation copy"), "{error}");
    assert!(held.is_dir() && fs::symlink_metadata(&held).unwrap().is_dir());
}

#[test]
fn a_link_a_killed_run_left_in_the_copy_is_gone_when_the_next_run_prepares_it() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path();
    let copies = tempfile::tempdir().unwrap();
    let folder = fixture_checkout(root);
    let folders = BTreeSet::from([folder.clone()]);
    {
        let scratch = Scratch::prepare(root, copies.path()).unwrap();
        std::mem::forget(scratch.link_folders(&folders).unwrap());
    }
    let scratch = Scratch::prepare(root, copies.path()).unwrap();
    let link = scratch.snapshot.source().join("target/acacia-dev/baseline-fixtures");
    assert!(
        fs::symlink_metadata(&link).is_err(),
        "the next run inherited a dead run's link"
    );
    let links = scratch.link_folders(&folders).unwrap();
    drop(links);
    assert_eq!(fs::read_to_string(folder.join("artifact")).unwrap(), "built");
}

#[test]
fn a_mutated_test_finds_a_file_staged_beside_the_baselines_test_executables() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path();
    let copies = tempfile::tempdir().unwrap();
    mutable_checkout(root);
    fs::write(
        root.join("src/lib.rs"),
        "pub fn answer() -> bool { true }\n#[cfg(test)] mod tests { #[test] fn works() {\n\
         let host = std::env::current_exe().unwrap();\n\
         let worker = host.parent().unwrap().join(format!(\"acacia-import-worker{}\", std::env::consts::EXE_SUFFIX));\n\
         assert_eq!(std::fs::read_to_string(worker).unwrap(), \"staged\");\n\
         assert!(super::answer()); } }\n",
    )
    .unwrap();
    let name = format!("acacia-import-worker{}", std::env::consts::EXE_SUFFIX);
    let beside = root.canonicalize().unwrap().join("target/debug/deps");
    fs::create_dir_all(&beside).unwrap();
    fs::write(beside.join(&name), "staged").unwrap();
    let output = root.join("target/mutants");

    let scratch = Scratch::prepare(root, copies.path()).unwrap();
    let links = scratch
        .link_staged(&scratch::staging_targets(root, Vec::new(), None))
        .unwrap();
    let link = root
        .canonicalize()
        .unwrap()
        .join("target/mutants/build/build/debug/deps")
        .join(&name);
    assert_eq!(fs::read_link(&link).unwrap(), beside.join(&name));
    let run = run_mutants(&scratch, &output);
    assert!(
        run.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    drop(links);
    assert!(fs::symlink_metadata(&link).is_err(), "the link outlived its guard");
    assert_eq!(fs::read_to_string(beside.join(&name)).unwrap(), "staged");
}

#[test]
fn nothing_staged_beside_the_baselines_test_executables_links_nothing() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path();
    let copies = tempfile::tempdir().unwrap();
    mutable_checkout(root);
    let scratch = Scratch::prepare(root, copies.path()).unwrap();
    let links = scratch
        .link_staged(&scratch::staging_targets(root, Vec::new(), None))
        .unwrap();
    assert!(!root.join("target/mutants/build/build/debug/deps").exists());
    drop(links);
}

#[test]
fn staged_files_are_looked_for_in_the_steps_targets_then_the_callers_then_the_checkouts() {
    let root = Path::new("/checkout");
    assert_eq!(
        scratch::staging_targets(
            root,
            vec![PathBuf::from("coverage-target"), PathBuf::from("/abs/target")],
            Some("inherited".into())
        ),
        [
            PathBuf::from("/checkout/coverage-target"),
            PathBuf::from("/abs/target"),
            PathBuf::from("/checkout/inherited"),
            PathBuf::from("/checkout/target"),
        ]
    );
    assert_eq!(
        scratch::staging_targets(root, Vec::new(), None),
        [PathBuf::from("/checkout/target")]
    );
}

#[test]
fn the_first_target_holding_the_staged_file_supplies_it() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path();
    let copies = tempfile::tempdir().unwrap();
    mutable_checkout(root);
    let root = root.canonicalize().unwrap();
    let name = format!("acacia-import-worker{}", std::env::consts::EXE_SUFFIX);
    let second = root.join("second/debug/deps");
    let third = root.join("third/debug/deps");
    for (folder, content) in [(&second, "second"), (&third, "third")] {
        fs::create_dir_all(folder).unwrap();
        fs::write(folder.join(&name), content).unwrap();
    }
    let scratch = Scratch::prepare(&root, copies.path()).unwrap();
    let targets = scratch::staging_targets(
        &root,
        vec![root.join("first"), root.join("second")],
        Some("third".into()),
    );
    let links = scratch.link_staged(&targets).unwrap();
    let link = root.join("target/mutants/build/build/debug/deps").join(&name);
    assert_eq!(fs::read_link(&link).unwrap(), second.join(&name));
    drop(links);
}
