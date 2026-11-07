use super::*;
use crate::cargo_inventory::InventoryTarget;

const POLICY_HEADER: &str =
    "kind\tstep_id\tname\tpackage\targs\ttargets\ttimeout\tfixture\tcapability";

fn policy_fixture(rows: &str) -> &'static str {
    leak(format!("{POLICY_HEADER}\n{rows}"))
}

fn inventory(packages: Vec<(&str, InventoryPackage)>) -> CargoInventory {
    CargoInventory {
        packages: packages
            .into_iter()
            .map(|(name, package)| (name.to_owned(), package))
            .collect(),
    }
}

fn package(features: &[&str], targets: Vec<InventoryTarget>) -> InventoryPackage {
    InventoryPackage {
        features: features
            .iter()
            .map(|feature| ((*feature).to_owned(), Vec::new()))
            .collect(),
        dependency_features: BTreeMap::new(),
        dependency_available_features: BTreeMap::new(),
        targets,
    }
}

fn target(
    name: &str,
    kind: InventoryKind,
    required_features: &[&str],
    doctest: bool,
) -> InventoryTarget {
    let target_kind = match kind {
        InventoryKind::Library => "lib",
        InventoryKind::Binary => "bin",
        InventoryKind::IntegrationTest => "test",
        _ => panic!("fixture target kind must use libtest"),
    };
    InventoryTarget {
        name: name.to_owned(),
        target_kind: target_kind.to_owned(),
        kind,
        required_features: required_features
            .iter()
            .map(|feature| (*feature).to_owned())
            .collect(),
        source_feature_gate: None,
        modules: BTreeMap::new(),
        module_feature_gates: BTreeMap::new(),
        ungated_tests: Vec::new(),
        tested_by_default: true,
        benched_by_default: false,
        uses_libtest_harness: true,
        doctest,
    }
}

fn library_package(name: &str) -> InventoryPackage {
    package(
        &["default"],
        vec![target(name, InventoryKind::Library, &[], true)],
    )
}

fn packages(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|package| (*package).to_owned()).collect()
}

#[test]
fn policy_contains_only_the_three_exception_shapes() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let catalog = policy::load(&root).unwrap();
    assert_eq!(catalog.explicit.len(), 45);
    assert_eq!(catalog.variants.len(), 13);
    let fresh_ids = catalog
        .explicit
        .iter()
        .find(|entry| entry.step_id == "breadth.acacia-core.fresh-ids")
        .unwrap();
    assert_eq!(fresh_ids.package, "acacia-core");
    assert_eq!(
        fresh_ids.args,
        [
            "test",
            "-p",
            "acacia-core",
            "--no-default-features",
            "--test",
            "integration"
        ]
    );
    assert_eq!(fresh_ids.targets.len(), 1);
    assert_eq!(
        fresh_ids.targets[0].target,
        CargoTestTarget::IntegrationTest("integration")
    );
    assert!(
        catalog
            .explicit
            .iter()
            .all(|entry| entry.name.is_some() && !entry.targets.is_empty())
    );
    assert!(
        catalog
            .variants
            .iter()
            .all(|entry| entry.name.is_none() && entry.targets.is_empty())
    );
    assert!(catalog.defaults.iter().all(|entry| {
        entry.args.is_some()
            || entry.timeout != 600
            || entry.fixture != Fixture::None
            || entry.capability != Capability::None
    }));
    let default_packages = catalog
        .defaults
        .iter()
        .map(|entry| entry.package)
        .collect::<BTreeSet<_>>();
    assert_eq!(default_packages.len(), catalog.defaults.len());
}

#[test]
fn policy_parser_rejects_malformed_exception_rows() {
    let unknown = policy_fixture("mystery\t-\t-\tacacia-core\t-\t-\t600\tnone\tnone\n");
    assert!(policy::parse(unknown).unwrap_err().contains("unknown kind"));

    let wrong_package = policy_fixture(
        "explicit\tbreadth.core\tfixture\tacacia-core\ttest|-p|acacia-render\tlib\t600\tnone\tnone\n",
    );
    assert!(
        policy::parse(wrong_package)
            .unwrap_err()
            .contains("exactly once")
    );

    let unsorted_targets = policy_fixture(
        "explicit\tbreadth.acacia-core.extra\tfixture\tacacia-core\ttest|-p|acacia-core\ttest:z,lib\t600\tnone\tnone\n",
    );
    assert!(
        policy::parse(unsorted_targets)
            .unwrap_err()
            .contains("strictly sorted")
    );
}

fn libtest(row: &Row) -> &Libtest {
    let RowKind::Libtest(libtest) = &row.kind else {
        panic!("breadth row `{}` must run libtest suites", row.id);
    };
    libtest
}

#[test]
fn generator_discovers_default_wide_targets_and_orders_step_ids() {
    let inventory = inventory(vec![
        ("acacia-alpha", {
            package(
                &["default"],
                vec![
                    target("acacia_alpha", InventoryKind::Library, &[], true),
                    target("runner", InventoryKind::Binary, &[], false),
                    target("contract", InventoryKind::IntegrationTest, &[], false),
                ],
            )
        }),
        ("acacia-beta", library_package("acacia_beta")),
    ]);
    let catalog = policy::parse(policy_fixture("")).unwrap();
    let rows = generate_rows(
        &inventory,
        &catalog,
        &packages(&["acacia-alpha", "acacia-beta"]),
    )
    .unwrap();

    assert_eq!(
        rows.iter().map(|row| row.id).collect::<Vec<_>>(),
        vec!["breadth.acacia-alpha", "breadth.acacia-beta"]
    );
    assert_eq!(rows[0].args, vec!["test", "-p", "acacia-alpha"]);
    let libtest = libtest(&rows[0]);
    assert!(libtest.package_wide);
    assert_eq!(
        libtest
            .suites
            .iter()
            .map(|suite| suite.target)
            .collect::<Vec<_>>(),
        vec![
            CargoTestTarget::Bin("runner"),
            CargoTestTarget::DocTests("acacia_alpha"),
            CargoTestTarget::Lib,
            CargoTestTarget::IntegrationTest("contract"),
        ]
    );
}

#[test]
fn wide_feature_configuration_controls_discovered_targets() {
    let inventory = inventory(vec![(
        "acacia-alpha",
        package(
            &["default", "gated"],
            vec![
                target("acacia_alpha", InventoryKind::Library, &[], true),
                target(
                    "gated_contract",
                    InventoryKind::IntegrationTest,
                    &["gated"],
                    false,
                ),
            ],
        ),
    )]);
    let breadth = packages(&["acacia-alpha"]);
    let default_rows = generate_rows(
        &inventory,
        &policy::parse(policy_fixture("")).unwrap(),
        &breadth,
    )
    .unwrap();
    assert_eq!(libtest(&default_rows[0]).suites.len(), 2);

    let configured = policy_fixture(
        "default\t-\t-\tacacia-alpha\ttest|-p|acacia-alpha|--features|gated\t-\t900\tnone\tnone\n",
    );
    let configured_rows =
        generate_rows(&inventory, &policy::parse(configured).unwrap(), &breadth).unwrap();
    assert_eq!(libtest(&configured_rows[0]).suites.len(), 3);
    assert_eq!(configured_rows[0].timeout, 900);
}

#[test]
fn variant_policy_replaces_the_default_step_and_derives_its_suites() {
    let inventory = inventory(vec![(
        "acacia-alpha",
        package(
            &["default", "gated"],
            vec![
                target("acacia_alpha", InventoryKind::Library, &[], true),
                target(
                    "gated_contract",
                    InventoryKind::IntegrationTest,
                    &["gated"],
                    false,
                ),
            ],
        ),
    )]);
    let catalog = policy::parse(policy_fixture(
        "variant\tbreadth.acacia-alpha.full\t-\tacacia-alpha\ttest|-p|acacia-alpha|--features|gated\t-\t600\tnone\tnone\n",
    ))
    .unwrap();
    let rows = generate_rows(&inventory, &catalog, &packages(&["acacia-alpha"])).unwrap();

    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "breadth.acacia-alpha.full");
    assert_eq!(rows[0].name, "acacia-alpha.full breadth tests");
    assert_eq!(libtest(&rows[0]).suites.len(), 3);
}

#[test]
fn policy_validation_rejects_stale_packages_and_features() {
    let inventory = inventory(vec![("acacia-alpha", library_package("acacia_alpha"))]);
    let breadth = packages(&["acacia-alpha"]);
    let stale_package = policy::parse(policy_fixture(
        "default\t-\t-\tacacia-missing\t-\t-\t300\tnone\tnone\n",
    ))
    .unwrap();
    assert!(
        generate_rows(&inventory, &stale_package, &breadth)
            .unwrap_err()
            .contains("absent from Cargo metadata")
    );

    let stale_feature = policy::parse(policy_fixture(
        "default\t-\t-\tacacia-alpha\ttest|-p|acacia-alpha|--features|missing\t-\t600\tnone\tnone\n",
    ))
    .unwrap();
    assert!(
        generate_rows(&inventory, &stale_feature, &breadth)
            .unwrap_err()
            .contains("unknown feature")
    );
}

#[test]
fn policy_validation_rejects_non_breadth_packages() {
    let inventory = inventory(vec![
        ("acacia-alpha", library_package("acacia_alpha")),
        ("acacia-named", library_package("acacia_named")),
    ]);
    let breadth = packages(&["acacia-alpha"]);
    let explicit = policy::parse(policy_fixture(
        "explicit\tbreadth.acacia-named.extra\textra\tacacia-named\ttest|-p|acacia-named|--lib\tlib\t600\tnone\tnone\n",
    ))
    .unwrap();
    let error = generate_rows(&inventory, &explicit, &breadth).unwrap_err();
    assert!(error.contains("acacia-named"), "{error}");
    assert!(error.contains("named-step or excluded"), "{error}");

    let default = policy::parse(policy_fixture(
        "default\t-\t-\tacacia-named\t-\t-\t300\tnone\tnone\n",
    ))
    .unwrap();
    let error = generate_rows(&inventory, &default, &breadth).unwrap_err();
    assert!(error.contains("acacia-named"), "{error}");
    assert!(error.contains("named-step or excluded"), "{error}");
}

fn fixture_row(fixture: Fixture, capability: Capability) -> TargetRow {
    TargetRow {
        step_id: "breadth.acacia-build.fixture",
        name: "fixture",
        package: "acacia-build",
        package_wide: false,
        args: vec!["test", "-p", "acacia-build", "--lib"],
        target_key: "lib",
        target: CargoTestTarget::Lib,
        lib_runner: None,
        timeout: 120,
        fixture,
        capability,
    }
}

#[test]
fn rows_carry_fixture_and_capability_wiring() {
    let sibling = build_rows(&[fixture_row(
        Fixture::SiblingImportWorker,
        Capability::DotnetToolchain,
    )])
    .unwrap();
    assert_eq!(
        sibling[0].waits,
        [IMPORT_WORKER_FIXTURE, BUILD_IMPORT_WORKER_FIXTURE]
    );
    assert!(sibling[0].workspace_env.is_empty());
    assert_eq!(sibling[0].host, Host::PerHost);

    let acceptance = build_rows(&[fixture_row(
        Fixture::AcceptanceExecutables,
        Capability::None,
    )])
    .unwrap();
    assert_eq!(
        acceptance[0].workspace_env,
        vec![
            ("ACACIA_ACCEPTANCE_ACACIA_PATH", ACCEPTANCE_ACACIA_CLI),
            ("ACACIA_IMPORT_FIXTURE_WORKER_PATH", IMPORT_FIXTURE_WORKER),
            (
                "ACACIA_ACCEPTANCE_EDITOR_UI_DRIVER_PATH",
                ACCEPTANCE_EDITOR_UI_DRIVER
            ),
        ]
    );
    assert_eq!(
        acceptance[0].waits,
        [
            IMPORT_WORKER_FIXTURE,
            "acceptance.fixture-acacia-cli",
            "acceptance.fixture-editor-ui-driver"
        ]
    );
    assert!(acceptance[0].env.contains(&(FIXTURE_DEBUGINFO_ENV, "0")));
    assert!(!sibling[0].env.contains(&(FIXTURE_DEBUGINFO_ENV, "0")));

    let gpu = build_rows(&[fixture_row(Fixture::None, Capability::GpuAdapter)]).unwrap();
    assert!(gpu[0].env.contains(&("ACACIA_REQUIRE_GPU", "1")));
    assert!(
        gpu[0]
            .env
            .contains(&("ACACIA_GPU_TEST_ADAPTER", "hardware"))
    );
    // Rows run their tests in parallel; a test that shares process state
    // with its siblings takes a lock for it.
    for row in [&acceptance[0], &sibling[0], &gpu[0]] {
        assert!(!row.env.iter().any(|(key, _)| *key == "RUST_TEST_THREADS"));
    }
    assert_eq!(Capability::GpuAdapter.probe(), Some("gpu-adapter-hardware"));
    assert_eq!(Capability::MetalToolchain.probe(), None);
}
