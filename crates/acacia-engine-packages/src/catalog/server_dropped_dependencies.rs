use std::collections::HashSet;

use super::RawEnginePackageSpec;

/// A package declares a dropped dependency only for an asset type its own
/// runtime loads on a server, and only of a type some package loads: any other
/// entry would name an edge no server build ever meets.
pub(super) fn validate_server_dropped_dependencies(packages: &[RawEnginePackageSpec]) {
    let loaded: HashSet<&str> = packages
        .iter()
        .flat_map(|package| &package.asset_types)
        .map(String::as_str)
        .collect();
    for package in packages {
        for (asset_type, dependency_types) in &package.server_dropped_dependencies {
            assert!(
                !package.server_runtime_features.is_empty(),
                "engine package {} drops server dependencies of {} but does not run on a server",
                package.id,
                asset_type
            );
            assert!(
                package.asset_types.contains(asset_type),
                "engine package {} drops server dependencies of {}, which is not among its asset types",
                package.id,
                asset_type
            );
            assert!(
                !dependency_types.is_empty(),
                "engine package {} names no server dependency of {} to drop",
                package.id,
                asset_type
            );
            let mut named = HashSet::new();
            for dependency_type in dependency_types {
                assert!(
                    named.insert(dependency_type),
                    "engine package {} drops the server dependency {} of {} more than once",
                    package.id,
                    dependency_type,
                    asset_type
                );
                assert!(
                    loaded.contains(dependency_type.as_str()),
                    "engine package {} drops the server dependency {} of {}, a type no package loads",
                    package.id,
                    dependency_type,
                    asset_type
                );
            }
        }
    }
}
