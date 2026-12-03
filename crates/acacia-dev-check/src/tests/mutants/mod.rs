use super::*;
use std::fs;

#[test]
fn mutation_edits_stay_in_a_prepared_snapshot_and_reports_reach_the_caller() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = 'snapshot-mutants'\nversion = '0.1.0'\nedition = '2021'\n[workspace]\n",
    )
    .unwrap();
    let source = "pub fn answer() -> bool { true }\n#[cfg(test)] mod tests { #[test] fn works() { assert!(super::answer()); } }\n";
    fs::write(root.join("src/lib.rs"), source).unwrap();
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
    let lock = fs::read(root.join("Cargo.lock")).unwrap();

    let mut command = cargo_subcommand_command("mutants");
    let snapshot = prepare_snapshot(root).unwrap();
    configure_mutants(&mut command, &snapshot, &root.join("target/mutants")).unwrap();
    let copied = command.get_current_dir().unwrap().to_path_buf();
    assert_ne!(copied.canonicalize().unwrap(), root.canonicalize().unwrap());
    assert!(!copied.join(".git").exists());
    command.args(["--package", "snapshot-mutants", "--file", "src/lib.rs", "--no-shuffle"]);
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    snapshot.finish(true).unwrap();
    assert!(!copied.exists());
    assert_eq!(fs::read_to_string(root.join("src/lib.rs")).unwrap(), source);
    assert_eq!(fs::read(root.join("Cargo.lock")).unwrap(), lock);
    let outcomes: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("target/mutants/mutants.out/outcomes.json")).unwrap()).unwrap();
    assert_eq!(outcomes["caught"], 1);
    assert_eq!(outcomes["total_mutants"], 1);

    // An aborted mutation command must discard its changed source as well.
    let aborted;
    {
        let mut command = cargo_subcommand_command("mutants");
        let snapshot = prepare_snapshot(root).unwrap();
        configure_mutants(&mut command, &snapshot, &root.join("target/mutants")).unwrap();
        aborted = command.get_current_dir().unwrap().to_path_buf();
        fs::write(aborted.join("src/lib.rs"), "pub fn answer() -> bool { false }").unwrap();
    }
    assert!(!aborted.exists());
    assert_eq!(fs::read_to_string(root.join("src/lib.rs")).unwrap(), source);

    // An ordinary check of the next copy must use original code even though
    // its restored source mtimes precede the last mutant's compilation.
    let snapshot = crate::cargo_hack::SourceSnapshot::prepare(root, 1, Command::output).unwrap();
    let mut baseline = Command::new("cargo");
    snapshot.configure(&mut baseline);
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
}
