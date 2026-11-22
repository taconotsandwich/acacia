use std::collections::BTreeSet;

use super::*;

#[test]
fn fixture_rows_build_distinct_executables_into_one_folder() {
    // Fixture steps may run at once in the shared folder. Each replaces only
    // its own executable there, because no two rows build the same name.
    let executables = FIXTURES
        .iter()
        .flat_map(|fixture| fixture.executable.target_names)
        .collect::<BTreeSet<_>>();
    assert_eq!(executables.len(), FIXTURES.len());
    let names = FIXTURES.map(|fixture| fixture.name);
    assert_eq!(names.iter().collect::<BTreeSet<_>>().len(), FIXTURES.len());
    let published = FIXTURES.map(|fixture| fixture.published);
    assert_eq!(
        published.iter().collect::<BTreeSet<_>>().len(),
        FIXTURES.len()
    );
    for fixture in FIXTURES {
        assert_eq!(fixture.executable.target_names.len(), 1, "{}", fixture.name);
        assert!(!fixture.args.contains(&"--target-dir"), "{}", fixture.name);
        assert!(
            fixture
                .build_args()
                .ends_with(&["--target-dir", FIXTURE_TARGET]),
            "{}",
            fixture.name
        );
    }
}

#[test]
fn fixture_command_requires_one_known_row() {
    for args in [vec![], vec!["unknown"], vec!["play-child", "extra"]] {
        let args = args.into_iter().map(str::to_owned).collect();
        let error = stage_fixture(args).unwrap_err();
        assert!(
            error.contains("fixture requires one of <import-worker|play-child|"),
            "{error}"
        );
    }
}

#[test]
fn libtest_fixture_overrides_explicit_test_profile_debuginfo() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::create_dir(root.join("src")).unwrap();
    std::fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"acacia-acceptance\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n[profile.dev]\ndebug = 1\n[profile.test]\ndebug = 1\n",
    )
    .unwrap();
    std::fs::write(
        root.join("Cargo.lock"),
        "version = 4\n[[package]]\nname = \"acacia-acceptance\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(root.join("src/lib.rs"), "pub fn worker() {}\n").unwrap();
    std::fs::write(
        root.join("build.rs"),
        "fn main() { assert_eq!(std::env::var(\"DEBUG\").unwrap(), \"false\"); }\n",
    )
    .unwrap();

    let executable = TEST_WORKER
        .build(root)
        .expect("libtest fixture disables test debuginfo");
    assert!(
        Command::new(executable)
            .arg("--list")
            .status()
            .unwrap()
            .success()
    );
}
