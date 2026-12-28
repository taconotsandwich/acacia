use super::*;
use crate::state::{AssetEntry, ConsoleLevel, EditorState, EditorStateError, Node};
use acacia_api_desc::{DescriptorKey, DescriptorValue, FieldType};
use acacia_asset::{ImportRecord, ManifestOutput, RuntimeRole};
use acacia_node::{NodeData, NodeHeader, NodeSettings};
use acacia_script_fields::field_map::BEHAVIOR_MANIFEST_SCHEMA;
use crate::project::DATA_MANIFEST_SCHEMA;
use acacia_script_fields::field_map::{FieldBlobEntry, FieldMapMetadata};
use field_map_writer::write_field_map;
use uuid::Uuid;

fn test_import_action(
    asset_id: AssetId,
    source_path: impl Into<String>,
    content_sha256: acacia_asset::Sha256Digest,
    target: ImportTarget,
    dependencies: Vec<acacia_asset::ImportAssetDependency>,
) -> acacia_asset::ImportActionIdentity {
    acacia_asset::ImportActionIdentity::new(
        acacia_asset::ImportPrimaryInput::new(
            asset_id,
            acacia_asset::AssetKey::project(source_path.into()).unwrap(),
            content_sha256,
        )
        .unwrap(),
        Vec::new(),
        dependencies,
        acacia_asset::ImporterSettings::empty(),
        target,
        acacia_asset::ImporterActionIdentity::new(
            "test.importer",
            "1",
            "test",
            "test-package",
            "acacia-test-engine",
            acacia_asset::ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap()
}

fn enable_test_engine_package(project_dir: &Path, package: &str) {
    let manifest_path = acacia_project::manifest::find_project_manifest(std::path::Path::new(&project_dir)).unwrap();
    let mut manifest = std::fs::read_to_string(&manifest_path)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    let enabled = manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .unwrap();
    if !enabled.iter().any(|value| value.as_str() == Some(package)) {
        enabled.push(package);
    }
    std::fs::write(manifest_path, manifest.to_string()).unwrap();
}

fn write_minimal_test_project_manifest(project_dir: &Path) {
    let manifest_path = acacia_project::manifest::find_project_manifest(project_dir)
        .unwrap_or_else(|_| project_dir.join("test-project.acaprj"));
    std::fs::write(manifest_path, "[engine.packages]\nenabled = []\n").unwrap();
}

#[test]
fn editor_resolves_existing_package_script_projects_for_the_entry_graph() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path().join("project");
    let package_dir = dir.path().join("pixel-fx");
    std::fs::create_dir_all(project_dir.join("assets/scripts/csharp")).unwrap();
    std::fs::create_dir_all(package_dir.join("dotnet/PixelFx")).unwrap();
    std::fs::write(
        project_dir.join("package-script-project.acaprj"),
        format!(
            r#"
[project]

[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[packages.pixel-fx]
path = "{}"
"#,
            package_dir.display()
        ),
    )
    .unwrap();
    std::fs::write(
        package_dir.join("package.toml"),
        r#"
[package]
name = "pixel-fx"
version = "0.1.0"

[exports]
scripts = ["dotnet/PixelFx/**/*.cs"]
"#,
    )
    .unwrap();
    std::fs::write(
        package_dir.join("dotnet/PixelFx/Effect.cs"),
        "public sealed class Effect {}",
    )
    .unwrap();
    let package_project = package_dir.join("dotnet/PixelFx/PixelFx.csproj");
    std::fs::write(&package_project, "<Project Sdk=\"Acacia.Sdk\" />").unwrap();

    let manifest = ProjectManifest::load(&project_dir).unwrap();
    let projects =
        build::resolve_existing_package_script_projects(&project_dir, &manifest).unwrap();

    assert_eq!(projects, vec![package_project.canonicalize().unwrap()]);
    let tools = acacia_project::scaffold::EnginePaths {
        engine_dll: PathBuf::from("/engine/Acacia.Engine.dll"),
        source_generator_dll: None,
        weaver_dll: None,
        editor_dll: None,
    };
    let args = editor_script_build_args(
        RuntimeRole::Client,
        &project_dir.join("assets/scripts/csharp/Game.csproj"),
        &project_dir.join("out"),
        &tools,
        "",
        &projects,
        &project_dir.join("assemblies.txt"),
    );
    assert!(args.iter().any(|arg| {
        arg == msbuild_property_arg(
            "AcaciaPackageScriptProjects",
            &projects[0].to_string_lossy(),
        )
        .as_str()
    }));
}

#[test]
fn editor_rejects_unresolved_package_state_before_building_scripts() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("editor-unresolved-package-test.acaprj"),
        r#"
[project]

[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[packages.remote-scripts]
git = "https://example.invalid/remote-scripts.git"
"#,
    )
    .unwrap();

    let manifest = ProjectManifest::load(dir.path()).unwrap();
    let error = build::resolve_existing_package_script_projects(dir.path(), &manifest)
        .unwrap_err()
        .to_string();

    assert!(error.contains("remote-scripts"));
    assert!(error.contains("package build/install"));
}

#[test]
fn source_reconciliation_preserves_acaciadata_v1_type() {
    let dir = tempfile::tempdir().unwrap();
    write_minimal_test_project_manifest(dir.path());
    let asset_path = dir.path().join("assets/data/typed.acaciadata");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(
        &asset_path,
        "type = \"acacia.test.TypedData\"\n\nvalue = 1\n",
    )
    .unwrap();

    let service = project_import_service_for_project(dir.path(), None).unwrap();
    load_asset_registry(&service, dir.path()).unwrap();
    let registry = read_test_registry(dir.path());
    assert_eq!(
        registry
            .lookup_by_path("assets/data/typed.acaciadata")
            .map(|entry| entry.type_name()),
        Some("acacia.test.TypedData")
    );
}

#[test]
fn source_reconciliation_rejects_untyped_acaciadata() {
    let dir = tempfile::tempdir().unwrap();
    write_minimal_test_project_manifest(dir.path());
    let asset_path = dir.path().join("assets/data/untyped.acaciadata");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "value = 1\n").unwrap();

    let service = project_import_service_for_project(dir.path(), None).unwrap();
    let error = load_asset_registry(&service, dir.path()).unwrap_err();

    assert!(
        matches!(
            &error,
            EditorProjectError::InvalidDataAssetTypeHeader(path)
                if path == "assets/data/untyped.acaciadata"
        ),
        "{error}"
    );
    assert!(acacia_asset::ProjectImportStore::open(dir.path())
        .unwrap()
        .registry()
        .all_entries()
        .is_empty());
}
