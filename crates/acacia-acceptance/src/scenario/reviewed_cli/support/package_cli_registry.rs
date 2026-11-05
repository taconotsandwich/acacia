use std::{fs, path::Path};

use acacia_pkg::registry::{PackageRegistry, REGISTRY_API_V1, RegistryEntry};
use semver::Version;

use super::local_registry::LocalRegistry;

#[path = "package_cli_registry/preflight.rs"]
mod preflight;

use preflight::preflight_production_registry;

pub(in crate::scenario) fn seed_production_registry(
    registry: &LocalRegistry,
    root: &Path,
) -> Result<(), String> {
    fs::create_dir_all(root.join("index/c1"))
        .map_err(|error| format!("create production registry index: {error}"))?;
    fs::write(
        root.join("config.toml"),
        "[registry]\nname = \"C11 Immutable Local Registry\"\napi_version = 1\n",
    )
    .map_err(|error| format!("write production registry config: {error}"))?;

    for (name, versions) in reviewed_registry_versions() {
        let mut lines = Vec::new();
        for version in versions {
            let version = Version::parse(version)
                .map_err(|error| format!("parse reviewed registry version: {error}"))?;
            let realization = registry.realization(name, &version)?;
            let entry = RegistryEntry {
                name: name.to_owned(),
                vers: version.to_string(),
                git: realization.repository.to_string_lossy().into_owned(),
                tag: format!("v{version}"),
                engine: "^0.1.0".to_owned(),
                deps: realization
                    .dependencies
                    .iter()
                    .map(|dependency| dependency.name.clone())
                    .collect(),
                yanked: false,
            };
            lines.push(
                serde_json::to_string(&entry)
                    .map_err(|error| format!("encode production registry entry: {error}"))?,
            );
        }
        fs::write(
            root.join("index/c1").join(name),
            format!("{}\n", lines.join("\n")),
        )
        .map_err(|error| format!("write production registry entry `{name}`: {error}"))?;
    }
    Ok(())
}

pub(in crate::scenario) fn validate_production_registry(root: &Path) -> Result<(), String> {
    let package_names = reviewed_registry_versions().map(|(name, _)| name);
    preflight_production_registry(root, &package_names)?;

    let registry = PackageRegistry::with_path("c11-local://registry-v1", root.to_owned());
    let config = registry
        .config()
        .map_err(|error| format!("validate production registry config: {error}"))?;
    if config.registry.api_version != REGISTRY_API_V1 {
        return Err(format!(
            "production registry API {} is not {REGISTRY_API_V1}",
            config.registry.api_version
        ));
    }
    for (name, versions) in reviewed_registry_versions() {
        let entries = registry
            .lookup(name)
            .map_err(|error| format!("validate production registry `{name}`: {error}"))?;
        if entries.len() != versions.len() {
            return Err(format!(
                "production registry `{name}` has {} entries instead of {}",
                entries.len(),
                versions.len()
            ));
        }
    }
    Ok(())
}

fn reviewed_registry_versions() -> [(&'static str, &'static [&'static str]); 5] {
    [
        ("c11-alpha", &["1.0.0"]),
        ("c11-beta", &["1.0.0"]),
        ("c11-shared", &["1.8.0", "2.1.0", "2.4.0"]),
        ("c11-cycle-a", &["1.0.0"]),
        ("c11-cycle-b", &["1.0.0"]),
    ]
}
