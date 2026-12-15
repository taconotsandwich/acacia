use super::*;
use crate::rows::{Host, Libtest, Suite, breadth::Capability};

fn row(id: &'static str, suites: Vec<Suite>) -> Row {
    Row {
        id,
        name: id,
        args: vec!["test", "-p", "acacia-alpha"],
        timeout: 600,
        host: Host::LinuxX86_64,
        tiers: &["linux"],
        env: Vec::new(),
        workspace_env: Vec::new(),
        waits: &[],
        kind: RowKind::Libtest(Libtest {
            package_wide: true,
            suites,
            capability: Capability::None,
        }),
    }
}

fn suite(package: &'static str, target: CargoTestTarget) -> Suite {
    Suite {
        package,
        target,
        lib_runner: None,
    }
}

#[test]
fn a_package_row_stays_listed_while_its_targets_hold_no_test() {
    let rows = [row(
        "breadth.acacia-alpha",
        vec![
            suite("acacia-alpha", CargoTestTarget::DocTests("acacia_alpha")),
            suite("acacia-alpha", CargoTestTarget::Lib),
        ],
    )];
    let mut judged = Vec::new();
    let result = refuse_stale(&["breadth.acacia-alpha"], &rows, |package, target| {
        judged.push((package.to_owned(), *target));
        Ok(None)
    });
    assert!(result.is_ok(), "{result:?}");
    // Doctests may hold no example, so only the library is read.
    assert_eq!(judged, [("acacia-alpha".to_owned(), CargoTestTarget::Lib)]);
}

#[test]
fn a_package_row_whose_target_holds_a_test_is_refused_naming_the_test() {
    let rows = [row(
        "breadth.acacia-alpha",
        vec![
            suite("acacia-alpha", CargoTestTarget::Lib),
            suite("acacia-alpha", CargoTestTarget::IntegrationTest("integration")),
        ],
    )];
    let error = refuse_stale(&["breadth.acacia-alpha"], &rows, |_, target| {
        Ok(matches!(target, CargoTestTarget::IntegrationTest(_)).then(|| "cases::pins".to_owned()))
    })
    .unwrap_err();
    assert!(
        matches!(
            &error,
            RowsError::BreadthPolicy(BreadthPolicyError::StaleRowsWithoutTests(entries))
                if entries == &[
                    "breadth.acacia-alpha: acacia-alpha defines the test `cases::pins` \
                     in integration test `integration`"
                ]
        ),
        "{error}"
    );
}

#[test]
fn a_target_row_whose_tests_named_steps_own_is_not_read() {
    let rows = [row(
        "breadth.acacia-alpha.viewport",
        vec![suite("acacia-alpha", CargoTestTarget::IntegrationTest("integration"))],
    )];
    let result = refuse_stale(&["breadth.acacia-alpha.viewport"], &rows, |_, _| {
        panic!("a target row's tests are the ownership partition's")
    });
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn every_stale_entry_is_named_in_one_error() {
    let rows = [
        row(
            "breadth.acacia-alpha",
            vec![suite("acacia-alpha", CargoTestTarget::Lib)],
        ),
        row(
            "breadth.acacia-beta",
            vec![suite("acacia-beta", CargoTestTarget::Bin("beta"))],
        ),
    ];
    let listed = ["breadth.acacia-alpha", "breadth.acacia-gone", "breadth.acacia-beta"];
    let error = refuse_stale(&listed, &rows, |package, _| Ok(Some(format!("{package}::pins")))).unwrap_err();
    let RowsError::BreadthPolicy(BreadthPolicyError::StaleRowsWithoutTests(entries)) = error else {
        panic!("expected StaleRowsWithoutTests, got {error}");
    };
    assert_eq!(
        entries,
        [
            "breadth.acacia-alpha: acacia-alpha defines the test `acacia-alpha::pins` in library",
            "breadth.acacia-gone: no breadth row has this id",
            "breadth.acacia-beta: acacia-beta defines the test `acacia-beta::pins` in binary `beta`",
        ]
    );
}

#[test]
fn the_first_test_is_found_in_a_module_the_root_declares() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("lib.rs");
    let libraries = MacroLibraries::default();
    std::fs::create_dir(directory.path().join("tests")).unwrap();
    std::fs::write(directory.path().join("tests/shown.rs"), "#[test]\nfn pins_shown() {}\n").unwrap();
    std::fs::write(
        &root,
        "pub fn shown() {}\n#[cfg(test)]\n#[path = \"tests/shown.rs\"]\nmod tests;\n",
    )
    .unwrap();
    assert_eq!(
        first_test(&root, &libraries).unwrap().as_deref(),
        Some("tests::pins_shown")
    );
    std::fs::write(
        &root,
        "mod inner {\n    #[cfg(test)]\n    mod tests {\n        #[test]\n        fn nested() {}\n    }\n}\n",
    )
    .unwrap();
    assert_eq!(
        first_test(&root, &libraries).unwrap().as_deref(),
        Some("inner::tests::nested")
    );
    std::fs::write(&root, "pub fn shown() {}\nmod inner {}\n").unwrap();
    assert_eq!(first_test(&root, &libraries).unwrap(), None);
}

#[test]
fn the_workspace_judges_every_package_editor_that_defines_tests() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let inventory = crate::cargo_inventory::CargoInventory::workspace(&root).unwrap();
    let rows = super::super::breadth_rows(&root, &inventory).unwrap();
    let row = rows
        .iter()
        .find(|row| row.id == "breadth.acacia-navigation3d-editor")
        .unwrap();
    assert_eq!(row.runner_kind(), Some("libtest"));
}
