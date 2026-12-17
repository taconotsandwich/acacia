use std::path::{Path, PathBuf};

use acacia_asset::{AssetKey, ImporterImplementation};

use crate::session::EditorSession;

#[test]
fn coordinator_imports_managed_assets_and_reimports_after_build_scripts() {
    let editor_dir = build_editor();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let scripts = root.join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts).unwrap();
    std::fs::write(
        root.join("acacia.toml"),
        "[project]\nname = \"importer-test\"\n[engine.packages]\nenabled = [\"acacia-script-cs\"]\n",
    )
    .unwrap();
    std::fs::write(
        scripts.join("importer_fixture.csproj"),
        format!(
            r#"<Project Sdk="Acacia.Sdk">
  <PropertyGroup>
    <TargetFramework>net10.0</TargetFramework>
    <AssemblyName>importer_fixture</AssemblyName>
  </PropertyGroup>
  <ItemGroup>
    <Reference Include="Acacia.Editor">
      <HintPath>{}/Acacia.Editor.dll</HintPath>
      <Private>false</Private>
    </Reference>
  </ItemGroup>
</Project>"#,
            editor_dir.display()
        ),
    )
    .unwrap();
    write_importer(&scripts, 1);
    let (mut session, _) = EditorSession::open_project(&root, None).unwrap();
    let built = session.build_scripts();
    assert!(built.is_success(), "{}", built.message);

    let source = root.join("assets/table.wiring");
    std::fs::write(&source, "original input").unwrap();
    let service = session.project_import_service().unwrap();
    assert!(
        service
            .catalog_snapshot()
            .unwrap()
            .importers()
            .iter()
            .any(|entry| entry.metadata().id == "fixture.wiring"),
        "Build Scripts must publish the managed importer; console={:?}",
        session.snapshot().console_entries,
    );
    let first = service
        .import_file(&source)
        .expect("the real coordinator must discover the project's managed importer");
    assert_eq!(first.importer_id, "fixture.wiring");
    assert!(first.executed);
    assert_eq!(output(&service, first.asset_id), "original input version=1");
    assert!(!service.import_file(&source).unwrap().executed);

    write_importer(&scripts, 2);
    let built = session.build_scripts();
    assert!(built.is_success(), "{}", built.message);
    assert_eq!(
        output(&service, first.asset_id),
        "original input version=2",
        "Build Scripts must refresh the shared coordinator and reimport changed importers"
    );
    let transaction = service.begin().unwrap();
    let record = transaction
        .manifest()
        .get(&AssetKey::project("assets/table.wiring").unwrap())
        .unwrap();
    assert_eq!(record.action.importer().algorithm_version(), "2");
    assert!(matches!(
        record.action.importer().implementation(),
        ImporterImplementation::Managed { .. }
    ));
    drop(transaction);
    service.shutdown().unwrap();
    drop(session);

    let (reopened, _) = EditorSession::open_project(&root, None).unwrap();
    let reopened_service = reopened.project_import_service().unwrap();
    assert_eq!(output(&reopened_service, first.asset_id), "original input version=2");
    assert!(!reopened_service.import_file(&source).unwrap().executed);
    reopened_service.shutdown().unwrap();
}

fn write_importer(scripts: &Path, version: u32) {
    std::fs::write(
        scripts.join("TableImporter.cs"),
        format!(
            r#"using System.IO;
using Acacia.Editor.Assets;

[AssetImporter("fixture.wiring", Version = {version}, Extensions = new[] {{ ".wiring" }})]
public sealed class TableImporter : AssetImporter
{{
    public override void Import(AssetImportContext context) =>
        context.SetMain(File.ReadAllText(context.SourcePath) + " version={version}");
}}
"#
        ),
    )
    .unwrap();
}

fn output(service: &acacia_import::ProjectImportService, id: acacia_core::AssetId) -> String {
    let transaction = service.begin().unwrap();
    std::fs::read_to_string(transaction.output_path(id).unwrap().unwrap()).unwrap()
}

fn build_editor() -> PathBuf {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let sdk = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default()).unwrap();
    let engine = acacia_scripting_build::WHOLE_ENGINE;
    let root = engine.output_root(&acacia_paths::engine_output_root(workspace).unwrap());
    // The editor build writes the engine's and the source generator's `obj`
    // under the whole engine's root, which the session's own builds in other
    // tests write too, so it holds that root's lock while MSBuild runs.
    let _output_lock = acacia_scripting_build::lock_engine_output_root(&root, None, &|| false).unwrap();
    let output = sdk
        .command_in(workspace)
        .args([
            "build",
            "dotnet/Acacia/Editor/Acacia.Editor.csproj",
            "--nologo",
            "-p:UseSharedCompilation=false",
        ])
        .args(engine.msbuild_arguments(&root))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    root.join("bin/Acacia.Editor/Debug/net10.0")
}
