use std::collections::BTreeSet;

use acacia_app::{App, MinimalPlugins};
use acacia_loader::AssetServer;

use super::*;
use crate::plugins;

fn loader_types(packages: &[String]) -> BTreeSet<String> {
    let config = runtime_config_with_packages(&packages.iter().map(String::as_str).collect::<Vec<_>>());
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    plugins::base::add_platform_plugins_before_gpu(&mut app, &config);
    plugins::packages::apply_runtime_config(&mut app, &config);
    app.world
        .resource::<AssetServer>()
        .loader_type_names()
        .map(str::to_owned)
        .collect()
}

fn runs_in_this_role(spec: &acacia_engine_packages::EnginePackageSpec) -> bool {
    if spec.runtime_features.is_empty() && spec.server_runtime_features.is_empty() {
        return true;
    }
    if cfg!(feature = "server") {
        !spec.server_runtime_features.is_empty()
    } else {
        !spec.runtime_features.is_empty()
    }
}

fn listed_by(packages: &[String]) -> BTreeSet<&'static str> {
    packages
        .iter()
        .filter_map(|id| acacia_engine_packages::package_spec(id))
        .flat_map(|spec| spec.asset_types.iter().copied())
        .collect()
}

#[test]
fn every_loader_a_package_set_registers_is_listed_by_a_package_in_the_set() {
    let core = loader_types(&["acacia-core".to_string()]);
    let mut unlisted = Vec::new();
    for spec in acacia_engine_packages::catalog()
        .iter()
        .filter(|spec| spec.id != "acacia-core")
    {
        let resolved = acacia_engine_packages::resolve_engine_packages([spec.id]).expect("a catalog package resolves");
        let packages: Vec<String> = resolved
            .enabled()
            .iter()
            .filter(|id| acacia_engine_packages::package_spec(id).is_some_and(runs_in_this_role))
            .cloned()
            .collect();
        let listed = listed_by(&packages);
        for type_name in loader_types(&packages) {
            if !core.contains(&type_name) && !listed.contains(type_name.as_str()) {
                unlisted.push(format!("{} registers {type_name}", spec.id));
            }
        }
    }
    assert!(
        unlisted.is_empty(),
        "loader types a package registers but no package in its closure lists: {unlisted:#?}"
    );
}
