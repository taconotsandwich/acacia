use super::*;

#[test]
fn fixture_reachability_reads_the_canonical_build_and_preserves_required_features() {
    let mut example = target(InventoryKind::Example);
    example.name = "controlled-play-child".to_owned();
    example.required_features = BTreeSet::from(["play-backend".to_owned()]);
    let mut package = package(example.clone());
    package
        .features
        .insert("play-backend".to_owned(), Vec::new());
    package
        .features
        .insert("default".to_owned(), vec!["play-backend".to_owned()]);
    package
        .features
        .insert("test-support".to_owned(), vec!["play-backend".to_owned()]);
    let mut inventory = CargoInventory {
        packages: BTreeMap::from([("acacia-play-child".to_owned(), package)]),
    };
    assert!(step_reaches_target(
        &[
            "cargo",
            "build",
            "-p",
            "acacia-play-child",
            "--example",
            "controlled-play-child",
        ],
        &inventory,
        "acacia-play-child",
        &example,
    ));
    let command = [
        "cargo",
        "run",
        "-p",
        "acacia-dev-fixtures",
        "--",
        "fixture",
        "controlled-play-child",
    ];
    assert!(step_reaches_target(
        &command,
        &inventory,
        "acacia-play-child",
        &example,
    ));
    let step = catalog_step("fixture.step", None, &command);
    assert!(!step_reach(&step, &inventory).unwrap().runs_tests());
    let features = &mut inventory
        .packages
        .get_mut("acacia-play-child")
        .unwrap()
        .features;
    features.remove("default");
    features.insert("test-support".to_owned(), Vec::new());
    assert!(!step_reaches_target(
        &command,
        &inventory,
        "acacia-play-child",
        &example,
    ));
}

#[test]
fn fixture_reachability_rejects_unknown_extra_foreign_and_overridden_commands() {
    let mut example = target(InventoryKind::Example);
    example.name = "controlled-play-child".to_owned();
    let inventory = CargoInventory {
        packages: BTreeMap::from([("acacia-play-child".to_owned(), package(example.clone()))]),
    };
    for command in [
        &[
            "cargo",
            "run",
            "-p",
            "acacia-dev-fixtures",
            "--",
            "fixture",
            "unknown",
        ][..],
        &[
            "cargo",
            "run",
            "-p",
            "acacia-dev-fixtures",
            "--",
            "fixture",
            "controlled-play-child",
            "extra",
        ],
        &[
            "cargo",
            "run",
            "-p",
            "foreign",
            "--",
            "fixture",
            "controlled-play-child",
        ],
        &[
            "cargo",
            "run",
            "-p",
            "acacia-dev-fixtures",
            "--bin",
            "foreign",
            "--",
            "fixture",
            "controlled-play-child",
        ],
        &[
            "cargo",
            "run",
            "-p",
            "acacia-dev-fixtures",
            "--manifest-path",
            "other/Cargo.toml",
            "--",
            "fixture",
            "controlled-play-child",
        ],
        &[
            "cargo",
            "run",
            "-p",
            "acacia-dev-fixtures",
            "--config",
            "build.jobs=1",
            "--",
            "fixture",
            "controlled-play-child",
        ],
        &[
            "cargo",
            "run",
            "-p",
            "acacia-dev-fixtures",
            "--unknown",
            "--",
            "fixture",
            "controlled-play-child",
        ],
        &[
            "cargo",
            "build",
            "-p",
            "acacia-dev-fixtures",
            "--",
            "fixture",
            "controlled-play-child",
        ],
    ] {
        assert!(
            !step_reaches_target(command, &inventory, "acacia-play-child", &example,),
            "{command:?}"
        );
    }
}
