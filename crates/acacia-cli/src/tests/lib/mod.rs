use std::collections::BTreeSet;
use std::path::Path;

use acacia_launcher::config::LauncherConfig;
use acacia_launcher::store::LauncherStore;

pub(crate) mod open_editor;

/// A launcher store in `home` whose project and package roots are beside it
/// there, so a test never reads the projects or packages of the user running it.
pub(crate) fn launcher_in(home: &Path) -> LauncherStore {
    let store = LauncherStore::at(home.join("launcher"));
    let config = LauncherConfig {
        project_root: home.join("projects"),
        package_root: home.join("packages"),
        ..LauncherConfig::default()
    };
    store.save_config(&config).unwrap();
    store
}

/// `value` as a reader of its JSON text gets it, whose floats can differ from
/// the written ones in their last bit. A value read from a file equals this one.
pub(crate) fn read_back(value: &serde_json::Value) -> serde_json::Value {
    serde_json::from_str(&value.to_string()).expect("a JSON value is JSON text")
}

/// The `acacia-cli` package as cargo resolves its manifest.
fn manifest() -> serde_json::Value {
    let output = std::process::Command::new(env!("CARGO"))
        .args(["metadata", "--no-deps", "--format-version", "1", "--manifest-path"])
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"))
        .output()
        .expect("run cargo metadata");
    assert!(
        output.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).expect("cargo metadata is JSON");
    metadata["packages"]
        .as_array()
        .expect("metadata lists packages")
        .iter()
        .find(|package| package["name"] == "acacia-cli")
        .expect("metadata lists acacia-cli")
        .clone()
}

fn feature_members(manifest: &serde_json::Value, feature: &str) -> BTreeSet<String> {
    manifest["features"][feature]
        .as_array()
        .unwrap_or_else(|| panic!("feature '{feature}' should be an array"))
        .iter()
        .map(|member| {
            member
                .as_str()
                .unwrap_or_else(|| panic!("feature '{feature}' members should be strings"))
                .to_string()
        })
        .collect()
}

/// A feature's command families: its members other than the engine package
/// features `just packages sync` generates, which each forward the package to
/// the build tool's feature of the same name.
fn command_families(manifest: &serde_json::Value, feature: &str) -> BTreeSet<String> {
    feature_members(manifest, feature)
        .into_iter()
        .filter(|member| !feature_members(manifest, member).contains(&format!("acacia-build?/{member}")))
        .collect()
}

#[test]
fn build_validation_is_owned_by_build_crate() {
    let manifest = manifest();

    assert_eq!(
        feature_members(&manifest, "build"),
        BTreeSet::from(["dep:acacia-build".to_string()]),
        "CLI build feature should depend on the build crate only",
    );
    let normal_dependencies = manifest["dependencies"]
        .as_array()
        .expect("CLI dependencies should be a list")
        .iter()
        .filter(|dependency| dependency["kind"].is_null())
        .map(|dependency| dependency["name"].as_str().expect("dependency name"))
        .collect::<BTreeSet<_>>();
    assert!(
        !normal_dependencies.contains("acacia-core") && !normal_dependencies.contains("acacia-loader"),
        "CLI must not own build validation dependencies directly"
    );
}

#[test]
fn default_features_expose_project_commands() {
    let manifest = manifest();

    assert_eq!(
        command_families(&manifest, "default"),
        BTreeSet::from([
            "build".to_string(),
            "lighting".to_string(),
            "run".to_string(),
            "test".to_string(),
        ]),
    );
    assert_eq!(
        feature_members(&manifest, "run"),
        BTreeSet::from(["build".to_string(), "dep:acacia-run".to_string()]),
        "run must retain its build dependency",
    );
}

#[test]
fn full_feature_exposes_every_optional_command_family() {
    let manifest = manifest();

    assert_eq!(
        feature_members(&manifest, "full"),
        BTreeSet::from(["default".to_string(), "editor".to_string(), "import".to_string(),]),
    );
    let mut families = command_families(&manifest, "default");
    families.extend(command_families(&manifest, "full"));
    families.remove("default");
    assert_eq!(
        families,
        BTreeSet::from([
            "build".to_string(),
            "editor".to_string(),
            "import".to_string(),
            "lighting".to_string(),
            "run".to_string(),
            "test".to_string(),
        ]),
    );
}
