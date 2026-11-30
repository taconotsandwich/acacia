use super::*;
use crate::{cargo_inventory::ModuleTest, cargo_selection::selects_test};

fn fixture() -> (
    Row,
    CargoInventory,
    BTreeMap<ExecutingTarget, BTreeSet<String>>,
) {
    let root = acacia_dev_support::workspace_root().unwrap();
    let mut inventory = CargoInventory::workspace(&root).unwrap();
    let policy = crate::rows::breadth::policy::load(&root).unwrap();
    let packages = crate::rows::breadth::breadth_packages(&inventory).unwrap();
    let mut row = crate::rows::breadth::generate_rows(&inventory, &policy, &packages)
        .unwrap()
        .into_iter()
        .find(|row| row.id == "breadth.acacia-shader-aot")
        .unwrap();
    row.args.extend(["--", "--test-threads=1", "--nocapture"]);
    let target = inventory
        .packages
        .get_mut("acacia-shader-aot")
        .unwrap()
        .targets
        .iter_mut()
        .find(|target| target.kind == InventoryKind::IntegrationTest)
        .unwrap();
    target.module_feature_gates.clear();
    let names = (0..1000)
        .map(|index| format!("gpu::render_case_{index:04}_with_a_long_registered_name"))
        .collect::<BTreeSet<_>>();
    target.ungated_tests = names
        .iter()
        .cloned()
        .chain([
            "gpu::render_case_0000_with_a_long_registered_name_layout".to_owned(),
            "cpu::reference_λ".to_owned(),
        ])
        .map(|name| ModuleTest {
            name,
            gate: None,
            ignored: false,
        })
        .collect();
    target.ungated_tests.push(ModuleTest {
        name: "cpu::ignored".to_owned(),
        gate: None,
        ignored: true,
    });
    let excluded = BTreeMap::from([(ExecutingTarget::IntegrationTest(target.name.clone()), names)]);
    (row, inventory, excluded)
}

#[test]
fn verifier_target_ids_are_kebab_case() {
    assert_eq!(
        verifier_target_name("tween_camera_allocations"),
        "tween-camera-allocations"
    );
}

#[test]
fn long_exclusions_keep_all_uncovered_cases_targets_and_harness_options() {
    let (row, inventory, excluded) = fixture();
    let all = excluded.values().flatten().cloned().collect();
    assert!(units(&exclude(&row.args, &all).unwrap()) > 32_767);
    let before = command_selection(&row.args).unwrap();
    let rows = bounded(row.clone(), &inventory, &excluded, &all).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].id, row.id);
    let RowKind::Libtest(original) = &row.kind else {
        panic!()
    };
    for suite in &original.suites {
        let selected = rows.iter().find(|row| matches!(&row.kind, RowKind::Libtest(libtest) if libtest.suites == [suite.clone()])).unwrap();
        assert!(units(&selected.args) < ARGUMENT_BUDGET);
        assert!(selected.args.contains(&"--test-threads=1"));
        assert!(selected.args.contains(&"--nocapture"));
        let selection = command_selection(&selected.args).unwrap();
        assert_eq!(selection.cargo.targets.len(), 1);
        if let CargoTestTarget::IntegrationTest(name) = suite.target {
            let excluded = &excluded[&ExecutingTarget::IntegrationTest(name.to_owned())];
            let target = inventory.packages[suite.package]
                .targets
                .iter()
                .find(|target| target.name == name)
                .unwrap();
            for test in &target.ungated_tests {
                assert_eq!(
                    runs_test(&selection, &BTreeSet::new(), test),
                    runs_test(&before, &BTreeSet::new(), test) && !excluded.contains(&test.name)
                );
            }
            assert!(selects_test(&selection, "cpu::reference_λ"));
        } else {
            assert!(selection.filters.is_empty() && selection.skips.is_empty());
        }
        assert_eq!(
            selected.runner_kind().is_none(),
            matches!(suite.target, CargoTestTarget::DocTests(_))
        );
    }
}

#[test]
fn long_retained_integration_cases_are_partitioned_exactly() {
    let (row, mut inventory, excluded) = fixture();
    let excluded_names = excluded
        .values()
        .flatten()
        .cloned()
        .collect::<BTreeSet<_>>();
    let retained = (0..500)
        .map(|index| {
            format!(
                "cpu::reference_case_{index:04}_with_an_uncovered_name_long_enough_to_require_partitioning"
            )
        })
        .collect::<Vec<_>>();
    let target = inventory
        .packages
        .get_mut("acacia-shader-aot")
        .unwrap()
        .targets
        .iter_mut()
        .find(|target| target.kind == InventoryKind::IntegrationTest)
        .unwrap();
    let target_name = target.name.clone();
    let cases = excluded_names
        .iter()
        .chain(&retained)
        .cloned()
        .collect::<Vec<_>>();
    target.ungated_tests = cases
        .iter()
        .cloned()
        .map(|name| ModuleTest {
            name,
            gate: None,
            ignored: false,
        })
        .collect();
    let rows = bounded(row, &inventory, &excluded, &excluded_names).unwrap();
    let integration_rows = rows
        .iter()
        .filter(|row| {
            matches!(
                &row.kind,
                RowKind::Libtest(libtest)
                    if libtest.suites.iter().any(|suite| {
                        matches!(
                            &suite.target,
                            CargoTestTarget::IntegrationTest(name) if name == &target_name
                        )
                    })
            )
        })
        .collect::<Vec<_>>();
    assert!(integration_rows.len() > 1);
    for name in cases {
        let test = ModuleTest {
            name: name.clone(),
            gate: None,
            ignored: false,
        };
        let selected = integration_rows
            .iter()
            .filter(|row| {
                runs_test(
                    &command_selection(&row.args).unwrap(),
                    &BTreeSet::new(),
                    &test,
                )
            })
            .count();
        assert_eq!(
            selected,
            if excluded_names.contains(&name) { 0 } else { 1 },
            "{name} must run in exactly one partition unless a named GPU step owns it"
        );
    }
}

#[test]
fn an_integration_suite_owned_entirely_elsewhere_does_not_run_everything() {
    let (row, mut inventory, excluded) = fixture();
    let all = excluded
        .values()
        .flatten()
        .cloned()
        .collect::<BTreeSet<_>>();
    let target = inventory
        .packages
        .get_mut("acacia-shader-aot")
        .unwrap()
        .targets
        .iter_mut()
        .find(|target| target.kind == InventoryKind::IntegrationTest)
        .unwrap();
    target.ungated_tests.retain(|test| all.contains(&test.name));
    let rows = bounded(row, &inventory, &excluded, &all).unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| !row.args.contains(&"--test")));
}
