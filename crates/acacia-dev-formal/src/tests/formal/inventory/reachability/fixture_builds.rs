use super::*;

#[test]
fn fixture_reachability_reads_the_canonical_build_and_preserves_required_features() {
    let mut binary = target(InventoryKind::Binary);
    binary.name = "acacia-play-child".to_owned();
    binary.required_features = BTreeSet::from(["play-backend".to_owned()]);
    let mut package = package(binary.clone());
    package.features.insert("play-backend".to_owned(), Vec::new());
    package
        .features
        .insert("default".to_owned(), vec!["play-backend".to_owned()]);
    package.features.insert("presentation".to_owned(), Vec::new());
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
            "--bin",
            "acacia-play-child",
        ],
        &inventory,
        "acacia-play-child",
        &binary,
    ));
    let command = [
        "cargo",
        "run",
        "-p",
        "acacia-dev-fixtures",
        "--",
        "fixture",
        "play-child",
    ];
    assert!(step_reaches_target(&command, &inventory, "acacia-play-child", &binary,));
    let step = catalog_step("fixture.step", None, &command);
    assert!(!step_reach(&step, &inventory).unwrap().runs_tests());
    let features = &mut inventory.packages.get_mut("acacia-play-child").unwrap().features;
    features.remove("default");
    features.insert("test-support".to_owned(), Vec::new());
    assert!(!step_reaches_target(&command, &inventory, "acacia-play-child", &binary,));
}

#[test]
fn fixture_reachability_rejects_unknown_extra_foreign_and_overridden_commands() {
    let mut binary = target(InventoryKind::Binary);
    binary.name = "acacia-play-child".to_owned();
    let inventory = CargoInventory {
        packages: BTreeMap::from([("acacia-play-child".to_owned(), package(binary.clone()))]),
    };
    for command in [
        &["cargo", "run", "-p", "acacia-dev-fixtures", "--", "fixture", "unknown"][..],
        &[
            "cargo",
            "run",
            "-p",
            "acacia-dev-fixtures",
            "--",
            "fixture",
            "play-child",
            "extra",
        ],
        &["cargo", "run", "-p", "foreign", "--", "fixture", "play-child"],
        &[
            "cargo",
            "run",
            "-p",
            "acacia-dev-fixtures",
            "--bin",
            "foreign",
            "--",
            "fixture",
            "play-child",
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
            "play-child",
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
            "play-child",
        ],
        &[
            "cargo",
            "run",
            "-p",
            "acacia-dev-fixtures",
            "--unknown",
            "--",
            "fixture",
            "play-child",
        ],
        &[
            "cargo",
            "build",
            "-p",
            "acacia-dev-fixtures",
            "--",
            "fixture",
            "play-child",
        ],
    ] {
        assert!(
            !step_reaches_target(command, &inventory, "acacia-play-child", &binary,),
            "{command:?}"
        );
    }
}
