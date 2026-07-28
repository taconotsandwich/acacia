fn all_tier_steps() -> Vec<Step> {
    let mut steps = Vec::new();
    for tier in VerifyTier::ALL {
        for step in tier.steps() {
            if !steps
                .iter()
                .any(|seen: &Step| seen.id.as_str() == step.id.as_str())
            {
                steps.push(step);
            }
        }
    }
    steps
}

fn init_whole_tree_workspace() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    std::fs::create_dir_all(root.join("crates/alpha/src")).unwrap();
    std::fs::create_dir_all(root.join("external/ui")).unwrap();
    std::fs::write(
        root.join("Cargo.toml"),
        b"[workspace]\nresolver = \"2\"\nmembers = [\"crates/alpha\"]\n",
    )
    .unwrap();
    std::fs::write(
        root.join("crates/alpha/Cargo.toml"),
        b"[package]\nname = \"alpha\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(
        root.join("crates/alpha/src/lib.rs"),
        b"pub fn value() -> u8 { 1 }\n",
    )
    .unwrap();
    std::fs::write(
        root.join("crates/alpha/build.rs"),
        b"fn main() { println!(\"cargo:rerun-if-changed=../../external/ui/theme.slint\"); }\n",
    )
    .unwrap();
    std::fs::write(
        root.join("external/ui/theme.slint"),
        b"export component Theme {}\n",
    )
    .unwrap();
    std::fs::write(root.join("external/ui/fixture.bin"), b"\0baseline").unwrap();
    run_git(root, &["init"]);
    run_git(root, &["config", "user.email", "test@example.com"]);
    run_git(root, &["config", "user.name", "Inputs Test"]);
    run_git(root, &["config", "commit.gpgsign", "false"]);
    run_git(root, &["add", "."]);
    run_git(root, &["commit", "-m", "workspace"]);
    temp
}

fn source_fingerprint(root: &Path, step: &Step) -> String {
    let pathspecs = step_pathspecs(root, std::slice::from_ref(step));
    FingerprintMemo::default()
        .fingerprint(root, &pathspecs[0], "test-salt")
        .expect("fingerprint the scratch workspace")
}

#[test]
fn every_verifier_step_binds_the_whole_repository_tree() {
    let steps = all_tier_steps();
    let pathspecs = step_pathspecs(Path::new("/unused"), &steps);

    assert_eq!(pathspecs.len(), steps.len());
    for (step, paths) in steps.iter().zip(pathspecs) {
        assert_eq!(
            paths,
            vec![".".to_string()],
            "{} must not claim an incomplete package-local source closure",
            step.id.as_str()
        );
    }
}

#[test]
fn cargo_fingerprint_tracks_a_sibling_build_script_input() {
    let temp = init_whole_tree_workspace();
    let root = temp.path();
    let step = test_step("package build", "cargo", vec!["build", "-p", "alpha"]);
    let first = source_fingerprint(root, &step);

    std::fs::write(
        root.join("external/ui/theme.slint"),
        b"export component ChangedTheme {}\n",
    )
    .unwrap();

    assert_ne!(
        first,
        source_fingerprint(root, &step),
        "a package-scoped command must still track workspace files read outside its package graph"
    );
}

#[test]
fn dotnet_fingerprint_tracks_rust_workspace_inputs() {
    let temp = init_whole_tree_workspace();
    let root = temp.path();
    let step = test_step(
        "managed build",
        "dotnet",
        vec!["build", "dotnet/Fixture.csproj"],
    );
    let first = source_fingerprint(root, &step);

    std::fs::write(
        root.join("crates/alpha/src/lib.rs"),
        b"pub fn value() -> u8 { 2 }\n",
    )
    .unwrap();

    assert_ne!(
        first,
        source_fingerprint(root, &step),
        "managed project imports and verifier behavior can depend on repository files outside dotnet"
    );
}

#[test]
fn whole_tree_fingerprint_tracks_untracked_files_outside_a_package() {
    let temp = init_whole_tree_workspace();
    let root = temp.path();
    let step = test_step("package check", "cargo", vec!["check", "-p", "alpha"]);
    let first = source_fingerprint(root, &step);

    std::fs::write(
        root.join("external/ui/new_panel.slint"),
        b"export component NewPanel {}\n",
    )
    .unwrap();

    assert_ne!(
        first,
        source_fingerprint(root, &step),
        "new authored inputs outside the package directory must invalidate a cached pass"
    );
}

#[test]
fn whole_tree_fingerprint_distinguishes_dirty_binary_contents() {
    let temp = init_whole_tree_workspace();
    let root = temp.path();
    let step = test_step("binary input", "cargo", vec!["check", "-p", "alpha"]);
    let binary = root.join("external/ui/fixture.bin");

    std::fs::write(&binary, b"\0first-dirty-content").unwrap();
    let first = source_fingerprint(root, &step);
    std::fs::write(&binary, b"\0second-dirty-content").unwrap();

    assert_ne!(
        first,
        source_fingerprint(root, &step),
        "two non-HEAD binary revisions must not collapse to Git's generic binary diff marker"
    );
}
