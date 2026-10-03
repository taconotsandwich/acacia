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
fn fixture_steps_name_their_row() {
    for fixture in FIXTURES {
        let staged = Fixture::staged_by(&fixture.step_args()).map(|row| row.name);
        assert_eq!(staged, Some(fixture.name));
    }
    for args in [
        &["run", "-p", "acacia-dev", "--", "fixture", "unknown"][..],
        &["run", "-p", "acacia-dev", "--", "acceptance-wasm-bindgen"],
        &[
            "build",
            "-p",
            "acacia-play-child",
            "--bin",
            "acacia-play-child",
        ],
    ] {
        assert!(Fixture::staged_by(args).is_none(), "{args:?}");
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
