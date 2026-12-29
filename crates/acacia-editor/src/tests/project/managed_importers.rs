use std::path::{Path, PathBuf};

use acacia_asset::{AssetKey, ImporterImplementation};

use crate::session::EditorSession;
use crate::state::ConsoleLevel;

#[test]
fn coordinator_imports_managed_assets_and_reimports_after_build_scripts() {
    let editor_dir = build_editor();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let scripts = root.join("assets/scripts/csharp");
    std::fs::create_dir_all(&scripts).unwrap();
    std::fs::write(
        root.join("importer-test.acaprj"),
        "[project]\n[engine.packages]\nenabled = [\"acacia-script-cs\"]\n",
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

    let (mut reopened, _) = EditorSession::open_project(&root, None).unwrap();
    let reopened_service = reopened.project_import_service().unwrap();
    assert_eq!(output(&reopened_service, first.asset_id), "original input version=2");
    assert!(!reopened_service.import_file(&source).unwrap().executed);

    std::fs::write(scripts.join("Broken.cs"), "this is not C#").unwrap();
    assert!(!reopened.build_scripts().is_success());
    reopened_service.shutdown().unwrap();
    drop(reopened);

    let (mut repaired, _) = EditorSession::open_project(&root, None).unwrap();
    std::fs::remove_file(scripts.join("Broken.cs")).unwrap();
    let built = repaired.build_scripts();
    assert!(built.is_success(), "{}", built.message);
    let repaired_service = repaired.project_import_service().unwrap();
    assert_eq!(
        output(&repaired_service, first.asset_id),
        "original input version=2",
        "the build after a failed one must bring the importer back"
    );
    assert!(!repaired_service.import_file(&source).unwrap().executed);
    repaired_service.shutdown().unwrap();
}

#[test]
fn a_project_opens_without_its_importers_when_their_assemblies_are_not_listed() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let list = acacia_paths::editor_script_metadata_assembly_list(&root);
    for (folder, file, text) in [
        (
            root.clone(),
            "importer-test.acaprj",
            "[engine.packages]\nenabled = []\n",
        ),
        (
            root.join("assets/scripts/csharp"),
            "game.csproj",
            "<Project Sdk=\"Acacia.Sdk\" />",
        ),
        (acacia_paths::editor_scripts_native_dir(&root), "game.dll", "built"),
    ] {
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(file), text).unwrap();
    }
    std::fs::create_dir_all(list.parent().unwrap()).unwrap();

    let moved = root.with_file_name("old-folder").join("game.dll");
    for listed in [None, Some(moved)] {
        if let Some(assembly) = &listed {
            std::fs::write(&list, assembly.to_str().unwrap()).unwrap();
        }
        let (session, _) = EditorSession::open_project(&root, None).unwrap();

        let console = session.snapshot().console_entries;
        let warned = console
            .iter()
            .filter(|entry| entry.level == ConsoleLevel::Warn && entry.message.contains(list.to_str().unwrap()))
            .count();
        assert_eq!(warned, 1, "{listed:?}: {console:?}");
        session.project_import_service().unwrap().shutdown().unwrap();
    }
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

pub(super) fn build_editor() -> PathBuf {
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
