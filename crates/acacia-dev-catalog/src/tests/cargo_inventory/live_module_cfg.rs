use super::live_module_cfg_gates::GATED_MODULES;
use super::*;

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
    assert_eq!(
        gates,
        GATED_MODULES
            .iter()
            .map(|&(package, target, module, canonical)| {
                (package, target, module, canonical.to_owned())
            })
            .collect::<Vec<_>>()
    );
}
