use std::{fs, process::Command};

use super::*;

fn derived() -> EngineProfile {
    EngineProfile {
        selector: "acacia-physics2d".to_string(),
        label: "derived".to_string(),
        source: "derived".to_string(),
        enabled: ["acacia-core", "acacia-physics", "acacia-physics2d"]
            .map(str::to_string)
            .to_vec(),
    }
}

#[test]
fn a_profile_names_its_label_source_and_package_count() {
    let profile = derived();
    assert_eq!(profile.describe(), "derived (3 packages)");
    assert_eq!(profile.arguments(), ["--engine-profile", "acacia-physics2d"]);
    assert_eq!(
        profile.announce(),
        "==> Engine profile derived (3 packages); every just plan and just check gets --engine-profile \
         acacia-physics2d"
    );
    let given = EngineProfile {
        selector: "2d".to_string(),
        label: "2d".to_string(),
        source: "given".to_string(),
        ..derived()
    };
    assert_eq!(given.describe(), "2d (given, 3 packages)");
    let core = EngineProfile {
        selector: "core".to_string(),
        label: "core".to_string(),
        enabled: vec!["acacia-core".to_string()],
        ..derived()
    };
    assert_eq!(core.describe(), "core (derived, 1 package)");
}

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(root)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn member(root: &Path, folder: &str, name: &str, source: &str) {
    let folder = root.join(folder);
    fs::create_dir_all(folder.join("src")).unwrap();
    fs::write(
        folder.join("Cargo.toml"),
        format!("[package]\nname = '{name}'\nversion = '0.1.0'\nedition = '2021'\n"),
    )
    .unwrap();
    fs::write(folder.join("src/lib.rs"), source).unwrap();
}

/// A committed workspace on `main`: `outer` gated on `acacia-ui`, and
/// `nested`, a member inside `outer`'s folder, gated on `acacia-audio`.
fn workspace() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nresolver = '2'\nmembers = ['crates/outer', 'crates/outer/nested']\n",
    )
    .unwrap();
    fs::write(root.join(".gitignore"), "target/\nCargo.lock\n").unwrap();
    member(
        root,
        "crates/outer",
        "outer",
        "#[cfg(feature = \"acacia-ui\")]\npub fn ui() {}\n",
    );
    member(
        root,
        "crates/outer/nested",
        "nested",
        "#[cfg(feature = \"acacia-audio\")]\npub fn audio() {}\n",
    );
    git(root, &["init", "--quiet", "--initial-branch=main"]);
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
            "fixture",
        ],
    );
    dir
}

#[test]
fn a_package_s_files_leave_out_its_nested_members_and_ignored_files() {
    let dir = workspace();
    let root = dir.path();
    fs::write(root.join("crates/outer/src/extra.rs"), "pub fn extra() {}\n").unwrap();
    fs::create_dir_all(root.join("crates/outer/target")).unwrap();
    fs::write(root.join("crates/outer/target/built.rs"), "").unwrap();
    let metadata = acacia_dev_support::workspace_metadata(root).unwrap();
    assert_eq!(
        package_paths(root, &metadata, "outer").unwrap(),
        [
            "crates/outer/Cargo.toml",
            "crates/outer/src/extra.rs",
            "crates/outer/src/lib.rs"
        ]
    );
    assert_eq!(
        package_paths(root, &metadata, "nested").unwrap(),
        ["crates/outer/nested/Cargo.toml", "crates/outer/nested/src/lib.rs"]
    );
    assert_eq!(
        package_paths(root, &metadata, "absent").unwrap_err(),
        "package absent is not a workspace member"
    );
}

#[test]
fn the_package_scope_derives_from_every_file_of_the_package() {
    let dir = workspace();
    let root = dir.path();
    let outer = resolve(root, None, Scope::Package("outer")).unwrap();
    assert_eq!((outer.source.as_str(), outer.label.as_str()), ("derived", "derived"));
    assert!(outer.enabled.iter().any(|id| id == "acacia-ui"), "{outer:?}");
    assert!(!outer.enabled.iter().any(|id| id == "acacia-audio"), "{outer:?}");
    // The selector it passes on selects the same packages again.
    let again = resolve(root, Some(outer.selector.as_str()), Scope::Everything).unwrap();
    assert_eq!(again.enabled, outer.enabled);
    assert_eq!(again.selector, outer.selector);

    let nested = resolve(root, None, Scope::Package("nested")).unwrap();
    assert!(nested.enabled.iter().any(|id| id == "acacia-audio"), "{nested:?}");
    assert!(!nested.enabled.iter().any(|id| id == "acacia-ui"), "{nested:?}");
}

#[test]
fn a_given_profile_overrides_the_derived_one() {
    let dir = workspace();
    let root = dir.path();
    let given = resolve(root, Some("acacia-audio"), Scope::Package("outer")).unwrap();
    assert_eq!(given.source, "given");
    assert_eq!(given.label, "custom");
    assert_eq!(given.selector, "acacia-audio");
    assert!(given.enabled.iter().any(|id| id == "acacia-audio"), "{given:?}");
    assert!(!given.enabled.iter().any(|id| id == "acacia-ui"), "{given:?}");
    assert!(resolve(root, Some("acacia-does-not-exist"), Scope::Everything).is_err());
}

#[test]
fn the_diff_scope_derives_from_the_change_and_files_from_themselves() {
    let dir = workspace();
    let root = dir.path();
    let clean = resolve(root, None, Scope::Diff { base: "main" }).unwrap();
    assert_eq!((clean.label.as_str(), clean.selector.as_str()), ("full", "full"));

    fs::write(
        root.join("crates/outer/nested/src/lib.rs"),
        "#[cfg(feature = \"acacia-audio\")]\npub fn audio() -> u8 { 1 }\n",
    )
    .unwrap();
    fs::write(root.join("crates/outer/src/extra.rs"), "pub fn extra() {}\n").unwrap();
    let changed = resolve(root, None, Scope::Diff { base: "main" }).unwrap();
    assert_eq!(changed.source, "derived");
    assert!(changed.enabled.iter().any(|id| id == "acacia-audio"), "{changed:?}");
    assert!(!changed.enabled.iter().any(|id| id == "acacia-ui"), "{changed:?}");

    let files = resolve(root, None, Scope::Files(&["crates/outer/src/lib.rs"])).unwrap();
    assert!(files.enabled.iter().any(|id| id == "acacia-ui"), "{files:?}");
    assert!(!files.enabled.iter().any(|id| id == "acacia-audio"), "{files:?}");

    let everything = resolve(root, None, Scope::Everything).unwrap();
    assert_eq!(
        (
            everything.label.as_str(),
            everything.source.as_str(),
            everything.selector.as_str()
        ),
        ("full", "derived", "full")
    );
}

#[test]
fn a_derived_selector_round_trips_to_the_same_packages_in_the_workspace() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let full = resolve(&root, None, Scope::Everything).unwrap();
    assert_eq!(full.selector, "full");
    let core = resolve(&root, None, Scope::Files(&["crates/acacia-dev-catalog/src/lib.rs"])).unwrap();
    assert_eq!(core.selector, "core");
    let cloth = resolve(&root, None, Scope::Files(&["crates/acacia-cloth/src/lib.rs"])).unwrap();
    assert_eq!(cloth.selector, "acacia-cloth");
    let phys2d = resolve(&root, None, Scope::Package("acacia-physics2d")).unwrap();
    assert!(phys2d.enabled.iter().any(|id| id == "acacia-physics2d"), "{phys2d:?}");
    for profile in [&full, &core, &cloth, &phys2d] {
        let again = resolve(&root, Some(&profile.selector), Scope::Everything).unwrap();
        assert_eq!(again.enabled, profile.enabled, "{}", profile.selector);
        assert_eq!(again.selector, profile.selector);
    }
    let given = resolve(&root, Some(" 2d "), Scope::Everything).unwrap();
    assert_eq!(given.selector, "2d");
    assert_eq!((given.label.as_str(), given.source.as_str()), ("2d", "given"));
}
