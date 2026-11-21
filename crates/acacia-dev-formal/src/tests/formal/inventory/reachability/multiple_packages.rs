use super::*;

#[test]
fn explicit_package_selections_reach_each_packages_configurations() {
    let first = target(InventoryKind::IntegrationTest);
    let mut second = first.clone();
    second.required_features.clear();
    let mut second_package = package(second.clone());
    second_package.features.remove("default");
    let inventory = CargoInventory {
        packages: BTreeMap::from([
            ("first".to_owned(), package(first.clone())),
            ("second".to_owned(), second_package),
        ]),
    };
    let command = ["cargo", "check", "-p", "first", "-p", "second", "--tests"];
    assert!(step_reaches_target(&command, &inventory, "first", &first));
    assert!(step_reaches_target(&command, &inventory, "second", &second));
    assert!(!step_reaches_target(
        &command,
        &inventory,
        "unselected",
        &second
    ));
    let mut gated_second = second;
    gated_second.required_features.insert("gated".to_owned());
    assert!(!step_reaches_target(
        &command,
        &inventory,
        "second",
        &gated_second
    ));
    let enabled = [&command[..], &["--features", "gated"]].concat();
    assert!(step_reaches_target(
        &enabled,
        &inventory,
        "second",
        &gated_second
    ));
    let invalid = [&command[..], &["--features", "missing"]].concat();
    assert!(!step_reaches_target(&invalid, &inventory, "first", &first));
}

#[test]
fn multi_package_compilation_does_not_claim_test_execution() {
    let mut suite = target(InventoryKind::IntegrationTest);
    suite.required_features.clear();
    suite.module_feature_gates.insert(
        "gated".into(),
        gated_module("gated", FeaturePredicate::Feature("gated".into())),
    );
    let inventory = CargoInventory {
        packages: BTreeMap::from([
            ("first".into(), package(suite.clone())),
            ("second".into(), package(suite)),
        ]),
    };
    for (subcommand, runs) in [("check", false), ("test", true)] {
        let command = [
            "cargo", subcommand, "-p", "first", "-p", "second", "--tests",
        ];
        let configurations =
            feature_configurations(&[catalog_step("fixture.step", None, &command)], &inventory)
                .unwrap();
        assert_eq!(configurations.len(), 2);
        assert!(
            configurations
                .iter()
                .all(|configuration| configuration.is_reachable() == runs)
        );
    }
}
