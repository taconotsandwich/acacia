use acacia_asset::REGISTRY_SCHEMA as FIXTURE_REGISTRY_SCHEMA;

use super::*;

/// A C# importer for `.wiring` sources, editor-only as every project's
/// importers are: the player's own script build never compiles it.
const WIRING_IMPORTER: &str = r#"#if ACACIA_EDITOR
using System.IO;
using Acacia.Editor.Assets;

[AssetImporter("fixture.wiring", Version = 1, Extensions = new[] { ".wiring" })]
public sealed class WiringImporter : AssetImporter
{
    public override void Import(AssetImportContext context) =>
        context.SetMain(File.ReadAllText(context.SourcePath) + " imported");
}
#endif
"#;

/// A C# project whose scripts declare [`WIRING_IMPORTER`], and one `.wiring`
/// source the registry binds to it.
fn project_with_a_managed_importer() -> (tempfile::TempDir, PathBuf, AssetId) {
    let directory = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(directory.path()).unwrap();
    std::fs::write(
        root.join("acacia.toml"),
        "[project]\nname = \"managed-importers\"\n[engine]\nversion = \"0.1.0\"\n\
         [engine.packages]\nenabled = [\"acacia-script-cs\"]\n",
    )
    .unwrap();
    let csproj = acacia_project::scaffold::ensure_csproj(&root, "managed-importers").unwrap();
    std::fs::write(csproj.with_file_name("WiringImporter.cs"), WIRING_IMPORTER).unwrap();
    std::fs::write(root.join("assets/table.wiring"), "table input").unwrap();
    let id = AssetId::new();
    write_project_registry(
        &root,
        &format!(
            r#"schema = {FIXTURE_REGISTRY_SCHEMA}
[[assets]]
id = "{id}"
path = "assets/table.wiring"
key = "project://assets/table.wiring"
type_name = "{type_name}"
[assets.importer]
importer_id = "fixture.wiring"
[assets.importer.settings]
"#,
            type_name = acacia_asset::asset_type_for_path("assets/table.wiring"),
        ),
    );
    (directory, root, id)
}

#[test]
fn client_and_server_builds_import_through_the_projects_managed_importers() {
    for role in [RuntimeRole::Client, RuntimeRole::Server] {
        let (_directory, root, id) = project_with_a_managed_importer();
        let ctx = BuildContext::new(&root, BuildProfile::Dev, TargetPlatform::Linux, role, None).unwrap();

        let service = assets::project_import_service_with_worker(&ctx, Some(fixture_import_worker_path()))
            .unwrap_or_else(|error| panic!("{role:?} build could not open its import service: {error}"));
        let output = assets::step_import(&ctx, &service).map(|()| {
            let transaction = service.begin().unwrap();
            let output = transaction
                .output_path(id)
                .unwrap()
                .expect("the import published an output");
            std::fs::read_to_string(output).unwrap()
        });
        service.shutdown().unwrap();

        let output = output
            .unwrap_or_else(|error| panic!("{role:?} build did not import through the managed importer: {error}"));
        assert_eq!(output, "table input imported", "{role:?}");
    }
}

#[test]
fn a_strict_build_whose_assets_bind_no_managed_importer_needs_no_editor_assembly() {
    let directory = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(directory.path()).unwrap();
    std::fs::write(
        root.join("acacia.toml"),
        "[project]\nname = \"plain-scripts\"\n[engine]\nversion = \"0.1.0\"\n\
         [engine.packages]\nenabled = [\"acacia-script-cs\"]\n",
    )
    .unwrap();
    let csproj = acacia_project::scaffold::ensure_csproj(&root, "plain-scripts").unwrap();
    std::fs::write(csproj.with_file_name("Mover.cs"), "public sealed class Mover { }\n").unwrap();
    let engine_dir = root.join("prebuilt-engine");
    std::fs::create_dir_all(&engine_dir).unwrap();
    std::fs::write(engine_dir.join("Acacia.Engine.dll"), b"engine").unwrap();
    let mut ctx = BuildContext::new(
        &root,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    ctx.managed_tool_source = acacia_paths::ManagedToolSource::EngineDir(engine_dir);

    let service = assets::project_import_service_with_worker(&ctx, Some(fixture_import_worker_path()))
        .unwrap_or_else(|error| panic!("the build could not open its import service: {error}"));
    let imported = assets::step_import(&ctx, &service);
    service.shutdown().unwrap();

    imported.unwrap_or_else(|error| panic!("the build did not import: {error}"));
}

#[test]
fn a_standalone_import_hosts_the_projects_managed_importers() {
    let (_directory, root, id) = project_with_a_managed_importer();
    fixture_import_worker_path();
    let target = acacia_asset::ImportTarget::standard("linux", ImportRole::Client).unwrap();

    let service = open_import_service(&root, &target, None, &std::sync::Arc::default())
        .unwrap_or_else(|error| panic!("the standalone import could not open its import service: {error}"));
    let output = service.import_all_report().map(|_| {
        let transaction = service.begin().unwrap();
        let output = transaction
            .output_path(id)
            .unwrap()
            .expect("the import published an output");
        std::fs::read_to_string(output).unwrap()
    });
    service.shutdown().unwrap();

    let output = output.unwrap_or_else(|error| panic!("the import did not run the managed importer: {error}"));
    assert_eq!(output, "table input imported");
}
