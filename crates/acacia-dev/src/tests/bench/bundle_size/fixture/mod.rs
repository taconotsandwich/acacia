
use super::*;

const SCAFFOLD_MANIFEST: &str = r#"[project]
name = "fixture"
version = "0.1.0"

[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-rendering2d"]

[build]
startup_world = "assets/worlds/main.acacia"
"#;

const SCAFFOLD_WORLD: &str = r#"[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "main"
format_version = 1

    [[node]]
    id = "00000000-0000-0000-0000-000000000002"
    name = "Root"
    dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-000000000003"
name = "Camera"
parent = "00000000-0000-0000-0000-000000000002"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[node.components.Camera2D]
Zoom = 1.0
BackgroundR = 0.08
BackgroundG = 0.10
BackgroundB = 0.14
BackgroundA = 1.0
Priority = 0
"#;

#[test]
fn manifest_is_one_exact_minimal_shipping_configuration() {
    let pinned = pinned_manifest(SCAFFOLD_MANIFEST).unwrap();
    let manifest = pinned.parse::<toml::Table>().unwrap();
    let enabled = manifest["engine"]["packages"]["enabled"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(enabled, PACKAGES);
    assert_eq!(
        manifest["build"]["release"]["opt_level"].as_str(),
        Some("z")
    );
    assert_eq!(
        manifest["build"]["release"]["pack_compression"].as_str(),
        Some("none")
    );
    let features = manifest["build"]["features"].as_table().unwrap();
    assert_eq!(features["async_loading"].as_bool(), Some(false));
    assert_eq!(features["runtime_codecs"].as_bool(), Some(false));
    assert_eq!(features["gamepad"].as_bool(), Some(false));
    assert_eq!(features["hot_reload"].as_bool(), Some(false));
    assert_eq!(features["submit_validation"].as_bool(), Some(false));
    assert_eq!(features["tracing_level"].as_str(), Some("off"));
    assert_eq!(
        manifest["native_plugins"][PLUGIN_KEY]["path"].as_str(),
        Some(PLUGIN_RELATIVE_PATH)
    );
    assert_eq!(
        manifest["native_plugins"][PLUGIN_KEY]["importers"].as_bool(),
        Some(false)
    );
}

#[test]
fn world_attaches_the_real_rust_script_to_a_2d_node() {
    let attached = world_with_script(SCAFFOLD_WORLD).unwrap();
    let world = attached.parse::<toml::Table>().unwrap();
    let nodes = world["node"].as_array().unwrap();
    let root = nodes[0].as_table().unwrap();
    let camera = nodes[1].as_table().unwrap();
    assert!(root.get("scripts").is_none());
    assert_eq!(camera["dimension"].as_str(), Some("2d"));
    assert!(camera["components"]["Camera2D"].as_table().is_some());
    assert!(camera["scripts"][SCRIPT_TYPE].as_table().is_some());
}

#[test]
fn fixture_source_exports_a_script_and_native_plugin() {
    assert!(PLUGIN_SOURCE.contains("#[script(access(write(Camera2D)))]"));
    assert!(PLUGIN_SOURCE.contains("impl Update for BundleProbe"));
    assert!(PLUGIN_SOURCE.contains("get_mut::<Camera2D>()"));
    assert!(PLUGIN_SOURCE.contains("background_color = [0.82, 0.06, 0.18, 1.0]"));
    assert!(PLUGIN_SOURCE.contains("export_scripts!();"));
    assert!(PLUGIN_SOURCE.contains("export_lib!"));
    assert!(PLUGIN_SOURCE.contains("exports: [_acacia_scripts]"));
    for forbidden in [
        "std::env",
        "std::fs",
        "println!",
        "eprintln!",
        "acacia_bundle_probe_marker",
    ] {
        assert!(!PLUGIN_SOURCE.contains(forbidden), "{forbidden}");
    }
}

#[test]
fn generated_plugin_declares_its_exact_runtime_surface() {
    let engine = tempfile::tempdir().unwrap();
    for crate_name in ["acacia-dylib", "acacia-render2d", "acacia-script-rs"] {
        let crate_dir = engine.path().join("crates").join(crate_name);
        fs::create_dir_all(&crate_dir).unwrap();
        fs::write(
            crate_dir.join("Cargo.toml"),
            format!("[package]\nname = \"{crate_name}\"\n"),
        )
        .unwrap();
    }
    let project = tempfile::tempdir().unwrap();
    install_rust_script_plugin(engine.path(), project.path()).unwrap();
    let plugin = project.path().join(PLUGIN_RELATIVE_PATH);
    let manifest = fs::read_to_string(plugin.join("Cargo.toml"))
        .unwrap()
        .parse::<toml::Table>()
        .unwrap();
    let dependencies = manifest["dependencies"].as_table().unwrap();
    assert_eq!(dependencies.len(), 3);
    assert_eq!(
        dependencies["acacia-dylib"]["default-features"].as_bool(),
        Some(false)
    );
    assert_eq!(
        dependencies["acacia-render2d"]["default-features"].as_bool(),
        Some(false)
    );
    assert_eq!(
        dependencies["acacia-render2d"]["features"]
            .as_array()
            .unwrap(),
        &[toml::Value::String("render".to_string())]
    );
    assert_eq!(
        dependencies["acacia-script-rs"]["features"]
            .as_array()
            .unwrap(),
        &[toml::Value::String("dimension-2d".to_string())]
    );
    assert_eq!(
        fs::read_to_string(plugin.join("src/lib.rs")).unwrap(),
        PLUGIN_SOURCE
    );
}

#[test]
fn malformed_scaffolds_are_rejected() {
    assert!(pinned_manifest("[project]\nname = \"x\"\n").is_err());
    assert!(world_with_script("[node_file]\nname = \"empty\"\n").is_err());
    let wrong_dimension = SCAFFOLD_WORLD.replacen("dimension = \"2d\"", "dimension = \"3d\"", 2);
    assert!(world_with_script(&wrong_dimension).is_err());
    let duplicate_camera = format!(
        "{SCAFFOLD_WORLD}\n[[node]]{}",
        SCAFFOLD_WORLD
            .split("[[node]]")
            .nth(2)
            .expect("camera node fixture")
            .replace(
                "00000000-0000-0000-0000-000000000003",
                "00000000-0000-0000-0000-000000000004"
            )
    );
    assert!(world_with_script(&duplicate_camera).is_err());
}

#[test]
fn dependency_paths_are_toml_string_literals() {
    let dir = tempfile::tempdir().unwrap();
    let crate_dir: PathBuf = dir.path().join("crates/acacia-script-rs");
    fs::create_dir_all(&crate_dir).unwrap();
    fs::write(
        crate_dir.join("Cargo.toml"),
        "[package]\nname = \"probe\"\n",
    )
    .unwrap();
    let literal = dependency_path(dir.path(), "acacia-script-rs").unwrap();
    let parsed: toml::Value =
        format!("path = {literal}").parse::<toml::Table>().unwrap()["path"].clone();
    assert_eq!(parsed.as_str(), crate_dir.to_str());
}
