use std::{collections::BTreeSet, env, process::ExitCode};

use acacia_bench::registry::BenchmarkRegistry;
use acacia_dev_catalog::cargo_inventory::{CargoInventory, InventoryKind};

mod feature_command;

fn main() -> ExitCode {
    acacia_dev_support::drop_cargo_run_environment();
    let args = env::args().skip(1).collect::<Vec<_>>();
    if let [command, arguments @ ..] = args.as_slice()
        && command == "with-benchmark-features"
    {
        return feature_command::run(arguments)
            .unwrap_or_else(|error| acacia_dev_support::task_exit(Err(error)));
    }
    acacia_dev_support::task_exit(match args.as_slice() {
        [command] if command == "build-groups" => {
            acacia_dev_catalog::step_catalog::print_build_groups()
        }
        [command, packages @ ..] if command == "benchmark-features" => benchmark_features(packages)
            .and_then(|features| {
                let json = serde_json::to_string(&features).map_err(|error| error.to_string())?;
                println!("{json}");
                Ok(())
            }),
        _ => acacia_dev_catalog::rows::rows(args),
    })
}

fn benchmark_features(packages: &[String]) -> Result<BTreeSet<String>, String> {
    let root = acacia_dev_support::workspace_root()?;
    let registry = BenchmarkRegistry::load(&root)?;
    let inventory = CargoInventory::workspace(&root)?;
    let mut targets = BTreeSet::new();
    for target in registry.targets.values() {
        let Some(package) = &target.package else {
            continue;
        };
        let identity = target
            .bench
            .as_ref()
            .map(|name| (name, InventoryKind::Bench))
            .or_else(|| {
                target
                    .example
                    .as_ref()
                    .map(|name| (name, InventoryKind::Example))
            });
        if let Some((name, kind)) = identity {
            targets.insert((package.clone(), name.clone(), kind));
        }
    }
    for experiment in &registry.manual_experiments {
        targets.insert((
            experiment.package.clone(),
            experiment.bench.clone(),
            InventoryKind::Bench,
        ));
    }
    if let Some(package) = inventory.packages.get(acacia_bench::PACKAGE_NAME) {
        targets.extend(
            package
                .targets
                .iter()
                .filter(|target| target.kind == InventoryKind::Binary)
                .map(|target| {
                    (
                        acacia_bench::PACKAGE_NAME.to_owned(),
                        target.name.clone(),
                        InventoryKind::Binary,
                    )
                }),
        );
    }
    let mut features = BTreeSet::new();
    for (package, name, kind) in targets {
        if !packages.contains(&package) {
            continue;
        }
        let metadata = inventory
            .packages
            .get(&package)
            .ok_or_else(|| format!("benchmark registry names unknown Cargo package {package}"))?;
        let target = metadata
            .targets
            .iter()
            .find(|target| target.name == name && target.kind == kind)
            .ok_or_else(|| {
                format!("benchmark registry names unknown Cargo target {package}:{name}")
            })?;
        features.extend(
            target
                .required_features
                .iter()
                .map(|feature| format!("{package}/{feature}")),
        );
    }
    Ok(features)
}
