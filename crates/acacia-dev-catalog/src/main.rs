use std::{collections::BTreeSet, env, process::ExitCode};

use acacia_bench::registry::BenchmarkRegistry;

mod feature_command;

fn main() -> ExitCode {
    acacia_dev_support::drop_cargo_run_environment();
    let args = env::args().skip(1).collect::<Vec<_>>();
    if let [command, arguments @ ..] = args.as_slice()
        && command == "with-benchmark-features"
    {
        return feature_command::run(arguments).unwrap_or_else(|error| acacia_dev_support::task_exit(Err(error)));
    }
    if let [command, arguments @ ..] = args.as_slice()
        && command == "covering-benchmarks"
    {
        return acacia_dev_support::task_exit(acacia_dev_catalog::covering::benchmarks::print(arguments));
    }
    match args.as_slice() {
        [command] if command == "build-groups" => {
            acacia_dev_support::task_exit(acacia_dev_catalog::step_catalog::print_build_groups())
        }
        [command] if command == "package-steps" => {
            acacia_dev_support::task_exit(acacia_dev_catalog::package_steps::package_steps())
        }
        [command, paths] if command == "covering" => {
            acacia_dev_support::task_exit(acacia_dev_catalog::covering::print(paths))
        }
        [command, selector] if command == "engine-profile" => {
            acacia_dev_support::task_exit(acacia_dev_catalog::engine_profile::print_engine_profile(selector))
        }
        _ => acacia_dev_support::task_exit(acacia_dev_catalog::rows::rows(args)),
    }
}

fn benchmark_features(packages: &[String]) -> Result<BTreeSet<String>, String> {
    use cargo_metadata::TargetKind;
    let root = acacia_dev_support::workspace_root().map_err(|error| error.to_string())?;
    let registry = BenchmarkRegistry::load(&root).map_err(|error| error.to_string())?;
    let mut features = BTreeSet::new();
    for target in registry.targets.values() {
        if let Some(package) = &target.package
            && packages.contains(package)
        {
            features.extend(target.features.iter().map(|feature| format!("{package}/{feature}")));
        }
    }
    for experiment in &registry.manual_experiments {
        if packages.contains(&experiment.package) {
            let (_, target) = registry
                .cargo
                .resolve(&experiment.package, &experiment.bench, TargetKind::Bench)
                .map_err(|error| error.to_string())?;
            features.extend(
                target
                    .required_features
                    .iter()
                    .map(|feature| format!("{}/{feature}", experiment.package)),
            );
        }
    }
    if packages.iter().any(|package| package == acacia_bench::PACKAGE_NAME)
        && let Some(package) = registry.cargo.packages.get(acacia_bench::PACKAGE_NAME)
    {
        for target in &package.targets {
            if target.kind.contains(&TargetKind::Bin) {
                features.extend(
                    target
                        .required_features
                        .iter()
                        .map(|feature| format!("{}/{feature}", package.name)),
                );
            }
        }
    }
    Ok(features)
}
