use super::*;

/// Every integration test module that only builds behind a feature gate, one
/// `package<TAB>target<TAB>module<TAB>canonical predicate` row each, sorted.
const GATED_MODULES: &str = include_str!("live_module_cfg_gates.tsv");

#[test]
fn live_module_cfg_inventory_pins_every_gated_integration_test_module() {
    let inventory = CargoInventory::workspace(&acacia_dev_support::workspace_root().unwrap())
        .expect("live inventory");
    let mut gates = inventory
        .packages
        .iter()
        .flat_map(|(package, metadata)| {
            metadata.targets.iter().flat_map(move |target| {
                target
                    .module_feature_gates
                    .iter()
                    .map(move |(name, module)| {
                        (
                            package.as_str(),
                            target.name.as_str(),
                            name.as_str(),
                            module.predicate.canonical(),
                        )
                    })
            })
        })
        .collect::<Vec<_>>();
    gates.sort();
    let pinned = GATED_MODULES
        .lines()
        .map(|row| match row.split('\t').collect::<Vec<_>>()[..] {
            [package, target, module, canonical] => (package, target, module, canonical.to_owned()),
            _ => panic!("gated module row `{row}` is not four tab-separated fields"),
        })
        .collect::<Vec<_>>();
    assert_eq!(gates, pinned);
}
