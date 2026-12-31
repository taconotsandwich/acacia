use std::collections::BTreeSet;

use acacia_loader::AssetServer;

use super::*;

/// The asset types a player of `packages` registers a loader for.
fn loader_types(packages: &[String]) -> BTreeSet<String> {
    let packages: Vec<&str> = packages.iter().map(String::as_str).collect();
    let app = composed_without_device(&packages);
    #[cfg(all(feature = "acacia-rendering", not(feature = "server")))]
    let app = with_shader_loader(app, &packages);
    app.world
        .resource::<AssetServer>()
        .loader_type_names()
        .map(str::to_owned)
        .collect()
}

/// `app` with the shader plugin a player that renders installs beside its
/// graphics device.
#[cfg(all(feature = "acacia-rendering", not(feature = "server")))]
fn with_shader_loader(mut app: App, packages: &[&str]) -> App {
    if runtime_config_with_packages(packages).has_rendering() {
        app.add_plugin(acacia_shader::ShaderPlugin::new(std::sync::Arc::default()));
    }
    app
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
    let mut unlisted = Vec::new();
    for spec in acacia_engine_packages::catalog() {
        let chosen = (spec.kind != acacia_engine_packages::EnginePackageKind::Required).then_some(spec.id);
        let resolved = acacia_engine_packages::resolve_engine_packages(chosen).expect("a catalog package resolves");
        let packages: Vec<String> = resolved
            .enabled()
            .iter()
            .filter(|id| acacia_engine_packages::package_spec(id).is_some_and(runs_in_this_role))
            .cloned()
            .collect();
        let listed = listed_by(&packages);
        for type_name in loader_types(&packages) {
            if !listed.contains(type_name.as_str()) {
                unlisted.push(format!("{} registers {type_name}", spec.id));
            }
        }
    }
    assert!(
        unlisted.is_empty(),
        "loader types a package registers but no package in its closure lists: {unlisted:#?}"
    );
}

/// The types whose assets the boot data store reads. A data asset is a script's
/// to decode, so no loader serves it.
#[cfg(feature = "server")]
const DATA_ASSETS: [&str; 1] = ["acacia.behavior.behaviorgraph"];

/// An export packs every asset type a package of its role lists, so a server
/// that has no loader for one of them fails the content it was given.
#[cfg(feature = "server")]
#[test]
fn a_server_registers_a_loader_for_every_asset_type_its_packages_list() {
    let packages = [
        ("acacia-animation3d", cfg!(feature = "acacia-animation3d")),
        ("acacia-behavior", cfg!(feature = "acacia-behavior")),
        ("acacia-core", cfg!(feature = "acacia-core")),
        ("acacia-terrain2d", cfg!(feature = "internal-server-terrain2d")),
        ("acacia-terrain3d", cfg!(feature = "internal-server-terrain3d")),
        ("acacia-tilemap", cfg!(feature = "internal-server-tilemap")),
        ("acacia-tilemap3d", cfg!(feature = "internal-server-tilemap3d")),
    ];
    assert_eq!(
        acacia_engine_packages::catalog()
            .iter()
            .filter(|spec| !spec.server_runtime_features.is_empty() && !spec.asset_types.is_empty())
            .map(|spec| spec.id)
            .collect::<BTreeSet<_>>(),
        packages.iter().map(|(id, _)| *id).collect(),
        "the packages a server loads assets for"
    );

    let mut misplaced = Vec::new();
    for (id, _) in packages.into_iter().filter(|(_, linked)| *linked) {
        let set = BTreeSet::from(["acacia-core".to_owned(), id.to_owned()])
            .into_iter()
            .collect::<Vec<_>>();
        let loaded = loader_types(&set);
        for type_name in listed_by(&set) {
            if loaded.contains(type_name) == DATA_ASSETS.contains(&type_name) {
                misplaced.push(format!("{id} lists {type_name}"));
            }
        }
    }
    assert!(
        misplaced.is_empty(),
        "asset types a server packs without a loader, or data assets with one: {misplaced:#?}"
    );
}
