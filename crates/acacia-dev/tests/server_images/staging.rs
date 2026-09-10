use super::support::{copy_dir_recursive, fixture_root};
use std::{fs, path::Path};
use toml::{Table, Value};

pub(super) fn stage_project(workspace: &Path, project: &Path, variant: &str) {
    for authored in ["assets", "native-scripts"] {
        let path = project.join(authored);
        if path.exists() {
            fs::remove_dir_all(&path)
                .unwrap_or_else(|error| panic!("replace {}: {error}", path.display()));
        }
    }
    copy_dir_recursive(&fixture_root("backend-conformance"), project);
    let native = variant != "coreclr";
    let managed = variant != "rust";
    let manifest_path = project.join("acacia.toml");
    let mut manifest = read_toml(&manifest_path);
    let mut packages = vec![
        "acacia-networking",
        "acacia-http",
        "acacia-platform-build",
        "acacia-platform-linux",
    ];
    if native {
        packages.push("acacia-script-rs");
    }
    if managed {
        packages.push("acacia-script-cs");
    }
    manifest["engine"]["packages"]["enabled"] = Value::Array(
        packages
            .into_iter()
            .map(|value| Value::String(value.into()))
            .collect(),
    );
    if native {
        let plugin = Table::from_iter([
            ("path".into(), Value::String("native-scripts".into())),
            ("importers".into(), Value::Boolean(false)),
        ]);
        manifest.as_table_mut().expect("manifest table").insert(
            "native_plugins".into(),
            Value::Table(Table::from_iter([(
                "conformance-native".into(),
                Value::Table(plugin),
            )])),
        );
        let cargo_path = project.join("native-scripts/Cargo.toml");
        let mut cargo = read_toml(&cargo_path);
        for dependency in [
            "acacia-ecs",
            "acacia-app",
            "acacia-script-rs",
            "acacia-net",
            "acacia-http",
        ] {
            cargo["dependencies"][dependency]["path"] = Value::String(
                workspace
                    .join("crates")
                    .join(dependency)
                    .to_string_lossy()
                    .into_owned(),
            );
        }
        if variant == "mixed" {
            cargo["features"]["default"] = Value::Array(vec![]);
        }
        write_toml(&cargo_path, &cargo);
    } else {
        fs::remove_dir_all(project.join("native-scripts"))
            .expect("remove unused native source from staged project");
    }
    if !managed {
        manifest
            .as_table_mut()
            .expect("manifest table")
            .remove("scripting");
        fs::remove_dir_all(project.join("assets/scripts"))
            .expect("remove unused managed source from staged project");
    }
    write_toml(&manifest_path, &manifest);
    let scene_path = project.join("assets/worlds/main.acacia");
    let mut scene = read_toml(&scene_path);
    let scripts = scene["node"].as_array_mut().expect("nodes")[0]["scripts"]
        .as_table_mut()
        .expect("scripts");
    if !managed {
        scripts.clear();
    }
    if managed {
        scripts.insert(
            "BackendConformance.ManagedServerProbe".into(),
            Value::Table(Table::new()),
        );
    }
    if native {
        scripts.insert(
            "conformance_native::NativeServerProbe".into(),
            Value::Table(Table::from_iter([
                ("start_server".into(), Value::Boolean(!managed)),
                ("start_client".into(), Value::Boolean(true)),
            ])),
        );
    }
    write_toml(&scene_path, &scene);
    stage_gameplay(project, variant);
}

fn read_toml(path: &Path) -> Value {
    let source =
        fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    toml::from_str(&source).unwrap_or_else(|error| panic!("parse {}: {error}", path.display()))
}

fn write_toml(path: &Path, value: &Value) {
    fs::write(path, toml::to_string_pretty(value).expect("serialize TOML"))
        .unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
}

const ACTOR_ASSET_ID: &str = "5da8be30-c997-4bac-86be-55d38e7db246";

fn stage_gameplay(project: &Path, variant: &str) {
    let actor_path = project.join("assets/nodes/actor.acacia");
    if variant == "rust" {
        let mut actor = read_toml(&actor_path);
        let scripts = actor["node"].as_array_mut().unwrap()[0]["scripts"]
            .as_table_mut()
            .unwrap();
        let fields = scripts
            .remove("BackendConformance.ConformanceActor")
            .unwrap();
        scripts.insert("conformance_native::ConformanceActor".into(), fields);
        write_toml(&actor_path, &actor);
    } else {
        let scene_path = project.join("assets/worlds/main.acacia");
        let mut scene = read_toml(&scene_path);
        scene["node"].as_array_mut().unwrap()[0]["scripts"]
            .as_table_mut()
            .unwrap()
            .insert(
                "BackendConformance.ConformanceGameplayServer".into(),
                Value::Table(Table::from_iter([(
                    "ActorAsset".into(),
                    Value::String(ACTOR_ASSET_ID.into()),
                )])),
            );
        write_toml(&scene_path, &scene);
    }
    let mut transaction = acacia_asset::ProjectImportStore::begin_write(project).unwrap();
    let mut registry: Value = toml::from_str(&transaction.registry().to_toml().unwrap()).unwrap();
    let entries = registry
        .as_table_mut()
        .unwrap()
        .entry("assets")
        .or_insert_with(|| Value::Array(vec![]))
        .as_array_mut()
        .unwrap();
    let actor = toml::from_str::<Value>(&format!(
        r#"
id = "{ACTOR_ASSET_ID}"
path = "assets/nodes/actor.acacia"
key = "project://assets/nodes/actor.acacia"
type_name = "acacia.node.nodeasset"
labels = []

[importer]
importer_id = "node"
[importer.settings]
"#
    ))
    .unwrap();
    if let Some(entry) = entries
        .iter_mut()
        .find(|entry| entry["path"].as_str() == Some("assets/nodes/actor.acacia"))
    {
        assert_eq!(
            entry["id"].as_str(),
            Some(ACTOR_ASSET_ID),
            "shared fixture asset identity"
        );
        entry
            .as_table_mut()
            .unwrap()
            .insert("importer".into(), actor["importer"].clone());
    } else {
        entries.push(actor);
    }
    *transaction.registry_mut() =
        acacia_asset::AssetRegistry::from_toml(&toml::to_string(&registry).unwrap()).unwrap();
    transaction.commit().unwrap();
}

pub(super) fn stage_browser(workspace: &Path, project: &Path) {
    stage_project(workspace, project, "coreclr");
    let manifest_path = project.join("acacia.toml");
    let mut manifest = read_toml(&manifest_path);
    manifest["engine"]["packages"]["enabled"] = Value::Array(
        [
            "acacia-networking",
            "acacia-window",
            "acacia-script-cs",
            "acacia-platform-build",
            "acacia-platform-web",
        ]
        .into_iter()
        .map(|package| Value::String(package.into()))
        .collect(),
    );
    write_toml(&manifest_path, &manifest);
    let scene_path = project.join("assets/worlds/main.acacia");
    let mut scene = read_toml(&scene_path);
    let scripts = scene["node"].as_array_mut().unwrap()[0]["scripts"]
        .as_table_mut()
        .unwrap();
    scripts.clear();
    scripts.insert(
        "BackendConformance.ConformanceGameplayClient".into(),
        Value::Table(Table::new()),
    );
    write_toml(&scene_path, &scene);
}
