use std::{fs, path::Path};

#[cfg(test)]
use std::path::PathBuf;

pub(super) const PROJECT_NAME: &str = "metal-2d-rust-z";
pub(super) const SCAFFOLD_TEMPLATE: &str = "2d-minimal";
pub(super) const SCRIPT_TYPE: &str = "acacia_bundle_probe::BundleProbe";

const PLUGIN_KEY: &str = "bundle_probe";
const PLUGIN_RELATIVE_PATH: &str = "native/bundle-probe";
const PACKAGES: [&str; 5] = [
    "acacia-rendering2d",
    "acacia-script-rs",
    "acacia-window",
    "acacia-platform-build",
    "acacia-platform-macos",
];

pub(super) fn configure(engine_root: &Path, project_dir: &Path) -> Result<(), String> {
    pin_manifest(&project_dir.join("acacia.toml"))?;
    install_rust_script_plugin(engine_root, project_dir)?;
    attach_rust_script(&project_dir.join("assets/worlds/main.acacia"))
}

fn pin_manifest(manifest_path: &Path) -> Result<(), String> {
    let text = fs::read_to_string(manifest_path).map_err(|error| {
        format!(
            "read scaffold manifest {}: {error}",
            manifest_path.display()
        )
    })?;
    let pinned = pinned_manifest(&text)?;
    fs::write(manifest_path, pinned)
        .map_err(|error| format!("write pinned manifest {}: {error}", manifest_path.display()))
}

fn pinned_manifest(text: &str) -> Result<String, String> {
    let mut manifest = text
        .parse::<toml::Table>()
        .map_err(|error| format!("parse scaffold manifest: {error}"))?;
    let packages = manifest
        .get_mut("engine")
        .and_then(toml::Value::as_table_mut)
        .and_then(|engine| engine.get_mut("packages"))
        .and_then(toml::Value::as_table_mut)
        .ok_or_else(|| "scaffold manifest has no [engine.packages] table".to_string())?;
    packages.insert(
        "enabled".to_string(),
        toml::Value::Array(
            PACKAGES
                .iter()
                .map(|package| toml::Value::String((*package).to_string()))
                .collect(),
        ),
    );

    let build = manifest
        .get_mut("build")
        .and_then(toml::Value::as_table_mut)
        .ok_or_else(|| "scaffold manifest has no [build] table".to_string())?;
    let mut release = toml::Table::new();
    release.insert(
        "opt_level".to_string(),
        toml::Value::String("z".to_string()),
    );
    release.insert(
        "pack_compression".to_string(),
        toml::Value::String("none".to_string()),
    );
    build.insert("release".to_string(), toml::Value::Table(release));

    let mut features = toml::Table::new();
    features.insert("async_loading".to_string(), toml::Value::Boolean(false));
    features.insert("runtime_codecs".to_string(), toml::Value::Boolean(false));
    features.insert("gamepad".to_string(), toml::Value::Boolean(false));
    features.insert("hot_reload".to_string(), toml::Value::Boolean(false));
    features.insert(
        "submit_validation".to_string(),
        toml::Value::Boolean(false),
    );
    features.insert(
        "tracing_level".to_string(),
        toml::Value::String("off".to_string()),
    );
    build.insert("features".to_string(), toml::Value::Table(features));

    let mut plugin = toml::Table::new();
    plugin.insert(
        "path".to_string(),
        toml::Value::String(PLUGIN_RELATIVE_PATH.to_string()),
    );
    plugin.insert("importers".to_string(), toml::Value::Boolean(false));
    let mut plugins = toml::Table::new();
    plugins.insert(PLUGIN_KEY.to_string(), toml::Value::Table(plugin));
    manifest.insert("native_plugins".to_string(), toml::Value::Table(plugins));

    toml::to_string(&manifest).map_err(|error| format!("serialize pinned manifest: {error}"))
}

fn install_rust_script_plugin(engine_root: &Path, project_dir: &Path) -> Result<(), String> {
    let plugin_dir = project_dir.join(PLUGIN_RELATIVE_PATH);
    fs::create_dir_all(plugin_dir.join("src")).map_err(|error| {
        format!(
            "create Rust script fixture {}: {error}",
            plugin_dir.display()
        )
    })?;
    let dylib_path = dependency_path(engine_root, "acacia-dylib")?;
    let render2d_path = dependency_path(engine_root, "acacia-render2d")?;
    let script_path = dependency_path(engine_root, "acacia-script-rs")?;
    let cargo_toml = format!(
        "[package]\n\
         name = \"acacia-bundle-probe\"\n\
         version = \"0.1.0\"\n\
         edition = \"2021\"\n\
         publish = false\n\
         \n\
         [workspace]\n\
         \n\
         [lib]\n\
         crate-type = [\"cdylib\", \"rlib\"]\n\
         \n\
         [dependencies]\n\
         acacia-dylib = {{ path = {dylib_path}, default-features = false }}\n\
         acacia-render2d = {{ path = {render2d_path}, default-features = false, features = [\"render\"] }}\n\
         acacia-script-rs = {{ path = {script_path}, features = [\"dimension-2d\"] }}\n",
    );
    fs::write(plugin_dir.join("Cargo.toml"), cargo_toml)
        .map_err(|error| format!("write Rust script fixture manifest: {error}"))?;
    fs::write(plugin_dir.join("src/lib.rs"), PLUGIN_SOURCE)
        .map_err(|error| format!("write Rust script fixture source: {error}"))
}

fn dependency_path(engine_root: &Path, crate_name: &str) -> Result<String, String> {
    let path = engine_root.join("crates").join(crate_name);
    if !path.join("Cargo.toml").is_file() {
        return Err(format!(
            "engine root has no crate '{crate_name}' at {}",
            path.display()
        ));
    }
    let path = path
        .to_str()
        .ok_or_else(|| format!("dependency path is not UTF-8: {}", path.display()))?;
    Ok(toml::Value::String(path.to_string()).to_string())
}

fn attach_rust_script(world_path: &Path) -> Result<(), String> {
    let text = fs::read_to_string(world_path)
        .map_err(|error| format!("read scaffold world {}: {error}", world_path.display()))?;
    let attached = world_with_script(&text)?;
    fs::write(world_path, attached)
        .map_err(|error| format!("write scripted world {}: {error}", world_path.display()))
}

fn world_with_script(text: &str) -> Result<String, String> {
    let mut world = text
        .parse::<toml::Table>()
        .map_err(|error| format!("parse scaffold world: {error}"))?;
    let nodes = world
        .get_mut("node")
        .and_then(toml::Value::as_array_mut)
        .ok_or_else(|| "scaffold world has no [[node]] array".to_string())?;
    let mut camera = None;
    for node in nodes {
        let node = node
            .as_table_mut()
            .ok_or_else(|| "scaffold world contains a non-table node".to_string())?;
        let is_camera = node
            .get("components")
            .and_then(toml::Value::as_table)
            .is_some_and(|components| components.contains_key("Camera2D"));
        if !is_camera {
            continue;
        }
        if camera.is_some() {
            return Err("scaffold world has more than one Camera2D node".to_string());
        }
        camera = Some(node);
    }
    let camera = camera.ok_or_else(|| "scaffold world has no Camera2D node".to_string())?;
    if camera.get("dimension").and_then(toml::Value::as_str) != Some("2d") {
        return Err("scaffold Camera2D node is not 2D".to_string());
    }
    let scripts = camera
        .entry("scripts")
        .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        .as_table_mut()
        .ok_or_else(|| "scaffold Camera2D node scripts value is not a table".to_string())?;
    if scripts
        .insert(
            SCRIPT_TYPE.to_string(),
            toml::Value::Table(toml::Table::new()),
        )
        .is_some()
    {
        return Err(format!(
            "scaffold Camera2D node already has script '{SCRIPT_TYPE}'"
        ));
    }
    toml::to_string(&world).map_err(|error| format!("serialize scripted world: {error}"))
}

const PLUGIN_SOURCE: &str = "\
use acacia_dylib::export_lib;\n\
use acacia_render2d::Camera2D;\n\
use acacia_script_rs::{export_scripts, script, ScriptCtx, Update};\n\
\n\
#[script(access(write(Camera2D)))]\n\
#[derive(Clone, Default)]\n\
struct BundleProbe;\n\
\n\
impl Update for BundleProbe {\n\
    fn update(&mut self, context: &mut ScriptCtx) {\n\
        let camera = context\n\
            .get_mut::<Camera2D>()\n\
            .expect(\"BundleProbe requires Camera2D on its node\");\n\
        camera.background_color = [0.82, 0.06, 0.18, 1.0];\n\
    }\n\
}\n\
\n\
export_scripts!();\n\
\n\
export_lib! {\n\
    name: \"acacia_bundle_probe\",\n\
    version: \"0.1.0\",\n\
    exports: [_acacia_scripts],\n\
}\n";

#[cfg(test)]
mod tests {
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
        let wrong_dimension =
            SCAFFOLD_WORLD.replacen("dimension = \"2d\"", "dimension = \"3d\"", 2);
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
}
