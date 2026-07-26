use std::{fs, path::Path};

use super::*;

fn source_fixture() -> ScenarioTempDir {
    let source = ScenarioTempDir::create().unwrap();
    populate_source_fixture(&source);
    source
}

fn populate_source_fixture(source: &ScenarioTempDir) {
    fs::write(
        source.path().join("acacia.toml"),
        b"[project]\nname = \"fixture\"\n",
    )
    .unwrap();
    fs::create_dir(source.path().join("assets")).unwrap();
    fs::write(source.path().join("assets/data.bin"), [0, 1, 2, 0xff, 0x7f]).unwrap();
}

#[test]
fn mutating_the_working_copy_does_not_mutate_the_source() {
    let source = source_fixture();
    let source_file = source.path().join("assets/data.bin");
    let original = fs::read(&source_file).unwrap();
    let workspace = FixtureWorkspace::copy_from(source.path()).unwrap();

    fs::write(
        workspace.working_root().join("assets/data.bin"),
        b"changed by scenario",
    )
    .unwrap();

    assert_eq!(fs::read(source_file).unwrap(), original);
    assert_eq!(
        workspace.source_root(),
        fs::canonicalize(source.path()).unwrap()
    );
    assert_ne!(workspace.source_root(), workspace.working_root());
}

#[test]
fn concurrent_scenarios_receive_distinct_working_roots() {
    let source = source_fixture();
    let first = FixtureWorkspace::copy_from(source.path()).unwrap();
    let second = FixtureWorkspace::copy_from(source.path()).unwrap();

    assert_ne!(first.scenario_root(), second.scenario_root());
    assert_ne!(first.working_root(), second.working_root());
    assert_eq!(
        fs::read(first.working_root().join("assets/data.bin")).unwrap(),
        fs::read(second.working_root().join("assets/data.bin")).unwrap()
    );
}

#[test]
fn stale_files_do_not_leak_and_scenario_roots_are_cleaned_up() {
    let source = source_fixture();
    let first_root;
    {
        let first = FixtureWorkspace::copy_from(source.path()).unwrap();
        first_root = first.scenario_root().to_owned();
        fs::write(first.working_root().join("stale.cache"), b"stale").unwrap();
    }
    assert!(!first_root.exists());

    let second = FixtureWorkspace::copy_from(source.path()).unwrap();
    let second_root = second.scenario_root().to_owned();
    assert_ne!(first_root, second_root);
    assert!(!second.working_root().join("stale.cache").exists());
    drop(second);
    assert!(!second_root.exists());
}

#[test]
fn traversal_fixture_names_fail_before_source_resolution() {
    for name in [
        "",
        ".",
        "..",
        "../core",
        "nested/core",
        r"nested\core",
        "/absolute",
    ] {
        let error = resolve_fixture_source(name, Path::new("/unused"), Path::new("/unused"))
            .expect_err("path-like fixture names must fail closed");
        assert!(error.to_string().contains("fixture name"));
    }
}

#[cfg(unix)]
#[test]
fn source_and_nested_symlinks_fail_closed() {
    use std::os::unix::fs::symlink;

    let source = source_fixture();
    let links = ScenarioTempDir::create().unwrap();
    let source_link = links.path().join("source-link");
    symlink(source.path(), &source_link).unwrap();
    let root_error = FixtureWorkspace::copy_from(&source_link).unwrap_err();
    assert!(root_error.to_string().contains("symbolic link"));

    symlink(
        source.path().join("assets/data.bin"),
        source.path().join("assets/data-link.bin"),
    )
    .unwrap();
    let nested_error = FixtureWorkspace::copy_from(source.path()).unwrap_err();
    assert!(nested_error.to_string().contains("symbolic link"));
}

#[cfg(unix)]
#[test]
fn non_regular_fixture_entries_fail_closed() {
    use std::os::unix::net::UnixListener;

    let source = ScenarioTempDir::create_under(Path::new("/tmp")).unwrap();
    populate_source_fixture(&source);
    let _listener = UnixListener::bind(source.path().join("fixture.socket")).unwrap();
    let error = FixtureWorkspace::copy_from(source.path()).unwrap_err();
    assert!(error
        .to_string()
        .contains("not a regular file or directory"));
}

#[cfg(unix)]
#[test]
fn binary_bytes_and_executable_permissions_are_preserved() {
    use std::os::unix::fs::PermissionsExt as _;

    let source = source_fixture();
    let executable = source.path().join("run-fixture");
    let bytes = [b'#', b'!', 0, 0xff, b'\n'];
    fs::write(&executable, bytes).unwrap();
    let mut permissions = fs::metadata(&executable).unwrap().permissions();
    permissions.set_mode(0o751);
    fs::set_permissions(&executable, permissions).unwrap();

    let workspace = FixtureWorkspace::copy_from(source.path()).unwrap();
    let copied = workspace.working_root().join("run-fixture");
    assert_eq!(fs::read(&copied).unwrap(), bytes);
    assert_eq!(
        fs::metadata(copied).unwrap().permissions().mode() & 0o777,
        0o751
    );
}
