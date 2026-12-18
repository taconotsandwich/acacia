use acacia_dev_catalog::engine_profile::{parse_enabled_profile, resolve_profile};

use super::*;

const PASSING_PLAN: &str = r#"{"steps":[{"id":"breadth.mutation-diff-fixture","env":{}}],"left_out":[]}"#;

/// Each `just plan` and `just check` call of a run: its subcommand and the
/// `--engine-profile` it was given, in the order the run made them.
fn just_calls(root: &Path) -> Vec<(String, Option<String>)> {
    fs::read_to_string(root.join("just-calls"))
        .unwrap()
        .lines()
        .filter(|line| !line.starts_with("probe::"))
        .map(|line| {
            let words: Vec<_> = line.split(' ').collect();
            let profile = words
                .windows(2)
                .find(|pair| pair[0] == "--engine-profile")
                .map(|pair| pair[1].to_string());
            (words[0].to_string(), profile)
        })
        .collect()
}

/// The enabled package count of the profile that turns on `ids`.
fn package_count(ids: &str) -> usize {
    parse_enabled_profile(ids).unwrap().enabled().len()
}

fn commit_all(root: &Path) {
    git(root, &["add", "."]);
    git(
        root,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--quiet",
            "-m",
            "change",
        ],
    );
}

#[test]
fn every_plan_and_check_of_a_diff_run_gets_the_core_default() {
    let root = repository();
    // A change gated on a package still runs at the default: no profile is
    // derived from what changed.
    fs::write(
        root.path().join("source file.rs"),
        "#[cfg(feature = \"acacia-physics2d\")]\nfn changed() {}\nfn original() {}\n",
    )
    .unwrap();
    fs::write(root.path().join("outcomes.json"), report([1, 0, 0, 0], &[])).unwrap();
    fs::write(root.path().join("exit-status"), "0").unwrap();
    let output = fake_cargo_run(root.path(), &["--base", "HEAD"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        stdout.contains(
            "==> Engine profile core (default, 1 package); every just plan and just check gets \
             --engine-profile core\n"
        ),
        "{stdout}"
    );
    // The gate's plan, the baseline's plan and its check: one profile.
    let calls = just_calls(root.path());
    assert_eq!(
        calls,
        [
            ("plan".to_string(), Some("core".to_string())),
            ("plan".to_string(), Some("core".to_string())),
            ("check".to_string(), Some("core".to_string())),
        ]
    );
    assert!(
        stdout.contains("score 100.00%; engine profile core (default, 1 package); "),
        "{stdout}"
    );
}

#[test]
fn a_diff_across_multiple_packages_passes_one_profile_to_every_plan_and_check() {
    let root = repository();
    let path = root.path();
    fs::write(
        path.join("Cargo.toml"),
        "[package]\nname = 'mutation-diff-fixture'\nversion = '0.1.0'\nedition = '2021'\n\
         [lib]\npath = 'source file.rs'\n[workspace]\nmembers = ['second']\n",
    )
    .unwrap();
    fs::create_dir_all(path.join("second/src")).unwrap();
    fs::write(
        path.join("second/Cargo.toml"),
        "[package]\nname = 'second'\nversion = '0.1.0'\nedition = '2021'\n",
    )
    .unwrap();
    fs::write(path.join("second/src/lib.rs"), "pub fn original() {}\n").unwrap();
    let generated = Command::new(env!("CARGO"))
        .args(["generate-lockfile", "--offline"])
        .current_dir(path)
        .output()
        .unwrap();
    assert!(
        generated.status.success(),
        "{}",
        String::from_utf8_lossy(&generated.stderr)
    );
    commit_all(path);

    fs::write(
        path.join("source file.rs"),
        "#[cfg(feature = \"acacia-physics2d\")]\nfn changed() {}\n",
    )
    .unwrap();
    fs::write(
        path.join("second/src/lib.rs"),
        "#[cfg(feature = \"acacia-audio\")]\npub fn changed() {}\n",
    )
    .unwrap();
    fs::write(path.join("outcomes.json"), report([1, 0, 0, 0], &[])).unwrap();
    fs::write(path.join("exit-status"), "0").unwrap();
    let plan = concat!(
        r#"{"steps":[{"id":"breadth.mutation-diff-fixture","env":{}},"#,
        r#"{"id":"breadth.second","env":{}}],"left_out":[]}"#
    );
    let output = fake_cargo_run_with_plan(path, &["diff", "--base", "HEAD"], plan, 0);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let selector = "core";
    let calls = just_calls(path);
    assert_eq!(
        calls,
        [
            ("plan".to_string(), Some(selector.to_string())),
            ("plan".to_string(), Some(selector.to_string())),
            ("check".to_string(), Some(selector.to_string())),
            ("plan".to_string(), Some(selector.to_string())),
            ("check".to_string(), Some(selector.to_string())),
        ]
    );
    assert_eq!(
        stdout.matches("; engine profile core (default, 1 package); ").count(),
        2,
        "{stdout}"
    );
}

#[test]
fn the_package_scope_runs_at_the_core_default() {
    let root = repository();
    // A file of the package names a package in a gate; the run still takes
    // the default.
    fs::write(
        root.path().join("unused.rs"),
        "#[cfg(feature = \"acacia-ui\")]\npub fn unused() {}\n",
    )
    .unwrap();
    commit_all(root.path());
    fs::write(root.path().join("outcomes.json"), report([1, 0, 0, 0], &[])).unwrap();
    fs::write(root.path().join("exit-status"), "0").unwrap();
    let output = fake_cargo_run_with_plan(root.path(), &["package", "mutation-diff-fixture"], PASSING_PLAN, 0);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let calls = just_calls(root.path());
    assert_eq!(calls.len(), 3, "{calls:?}");
    assert!(
        calls.iter().all(|(_, profile)| profile.as_deref() == Some("core")),
        "{calls:?}"
    );
    assert!(
        stdout.contains("; engine profile core (default, 1 package); "),
        "{stdout}"
    );
}

#[test]
fn a_given_engine_profile_overrides_the_default_in_every_call() {
    // Override in `diff` scope.
    let root = repository();
    fs::write(
        root.path().join("source file.rs"),
        "#[cfg(feature = \"acacia-ui\")]\nfn changed() {}\n",
    )
    .unwrap();
    fs::write(root.path().join("outcomes.json"), report([1, 0, 0, 0], &[])).unwrap();
    fs::write(root.path().join("exit-status"), "0").unwrap();
    let output = fake_cargo_run_with_plan(
        root.path(),
        &["diff", "--base", "HEAD", "--engine-profile", "acacia-audio"],
        PASSING_PLAN,
        0,
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let count = package_count("acacia-audio");
    let calls = just_calls(root.path());
    assert_eq!(calls.len(), 3, "{calls:?}");
    assert!(
        calls
            .iter()
            .all(|(_, profile)| profile.as_deref() == Some("acacia-audio")),
        "{calls:?}"
    );
    assert!(
        stdout.contains(&format!("; engine profile custom (given, {count} packages); ")),
        "{stdout}"
    );

    // Override in `package` scope.
    let root = repository();
    fs::write(
        root.path().join("unused.rs"),
        "#[cfg(feature = \"acacia-ui\")]\npub fn unused() {}\n",
    )
    .unwrap();
    commit_all(root.path());
    fs::write(root.path().join("outcomes.json"), report([1, 0, 0, 0], &[])).unwrap();
    fs::write(root.path().join("exit-status"), "0").unwrap();
    let output = fake_cargo_run_with_plan(
        root.path(),
        &["package", "mutation-diff-fixture", "--engine-profile", "acacia-audio"],
        PASSING_PLAN,
        0,
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let calls = just_calls(root.path());
    assert_eq!(calls.len(), 3, "{calls:?}");
    assert!(
        calls
            .iter()
            .all(|(_, profile)| profile.as_deref() == Some("acacia-audio")),
        "{calls:?}"
    );
    assert!(
        stdout.contains(&format!(
            "==> Engine profile custom (given, {count} packages); every just plan and just check gets \
             --engine-profile acacia-audio\n"
        )),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!("; engine profile custom (given, {count} packages); ")),
        "{stdout}"
    );

    let root = repository();
    let output = run(
        root.path(),
        &["package", "mutation-diff-fixture", "--engine-profile", " "],
    );
    assert_failed_with("an empty profile", &output, "--engine-profile must not be empty");
}

#[test]
fn a_sweep_runs_at_the_core_default_and_at_full_only_when_named() {
    let root = repository();
    let output = fake_cargo_run(root.path(), &["sweep"]);
    assert_failed_with("recorded sweep", &output, "cargo mutants failed");
    assert_eq!(
        just_calls(root.path()),
        [("plan".to_string(), Some("core".to_string()))]
    );

    // A named bundled profile is read from the checkout, as in the workspace.
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = repository();
    let profiles = root.path().join("crates/acacia-engine-packages/profiles/editor");
    fs::create_dir_all(&profiles).unwrap();
    fs::copy(
        workspace.join("crates/acacia-engine-packages/profiles/editor/full.toml"),
        profiles.join("full.toml"),
    )
    .unwrap();
    let output = fake_cargo_run(root.path(), &["sweep", "--engine-profile", "full"]);
    assert_failed_with("recorded sweep", &output, "cargo mutants failed");
    assert_eq!(
        just_calls(root.path()),
        [("plan".to_string(), Some("full".to_string()))]
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(&format!(
            "==> Engine profile full (given, {} packages); every just plan and just check gets \
             --engine-profile full\n",
            resolve_profile(&workspace, Some("full")).unwrap().enabled.len()
        )),
        "{stdout}"
    );
}

#[test]
fn a_package_the_engine_profile_leaves_out_is_not_mutated() {
    let plan = concat!(
        r#"{"steps":[],"left_out":[{"id":"breadth.mutation-diff-fixture","missing_hosts":[],"#,
        r#""missing_producers":[],"profile_reason":"full only"}]}"#,
    );
    let root = repository();
    fs::write(root.path().join("source file.rs"), "fn changed() {}\n").unwrap();
    let output = fake_cargo_run_with_plan(root.path(), &["--base", "HEAD"], plan, 0);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}");
    assert!(
        stdout.contains("==> Outside the engine profile, left out: mutation-diff-fixture (full only)\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("No host-runnable Rust source changes to test."),
        "{stdout}"
    );
    assert!(!root.path().join("check-args").exists());
    assert!(!root.path().join("mutants-args").exists());

    let root = repository();
    let output = fake_cargo_run_with_plan(root.path(), &["package", "mutation-diff-fixture"], plan, 0);
    assert_failed_with(
        "a package outside the profile",
        &output,
        "package mutation-diff-fixture is left out by engine profile core (default, 1 package) (full only)",
    );
    assert!(!root.path().join("check-args").exists());
}
