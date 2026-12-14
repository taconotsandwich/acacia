use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use acacia_asset::{ImportTarget, ProjectImportStore, hash_file};
use acacia_import::{
    ImportFailureKind, ManagedImporterAssembly, ManagedImporterRuntime, WorkerPoolConfig,
    start_project_import_service_fixture,
};
use acacia_import_protocol::WorkerInitialization;

use crate::support;

#[test]
fn project_service_imports_copy_source_through_worker() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        r#"
[project]
name = "worker-copy"

[engine]
version = "test-engine"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    let assets = project.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    let source = assets.join("message.txt");
    std::fs::write(&source, b"process-backed import").unwrap();

    let target = ImportTarget::default();
    let import_service = support::import_service(project.path(), target.clone(), &[]);
    let outcome = import_service.import_file(&source).unwrap();
    let store = ProjectImportStore::open(project.path()).unwrap();
    let output = store.output_path(&target, outcome.asset_id).unwrap().unwrap();
    assert_eq!(std::fs::read(output).unwrap(), b"process-backed import");
}

#[test]
fn managed_importer_preserves_error_messages_larger_than_one_megabyte() {
    const FIXTURE_ASSEMBLY: &str = "large_error_importer_fixture";
    const IMPORTER_SOURCE: &str = r#"using Acacia.Editor.Assets;

namespace Fixture.Import;

[AssetImporter("acme.large-error", Version = 1, Extensions = new[] { ".largeerr" })]
public sealed class LargeErrorImporter : AssetImporter
{
    public override void Import(AssetImportContext context)
    {
        throw new System.InvalidOperationException(new string('x', 2 * 1024 * 1024) + ":tail-sentinel");
    }
}
"#;

    let editor_dir = managed_editor_dir();
    let generator_dll = source_generator_dll();
    let fixture_dir = tempfile::tempdir().expect("create managed fixture tempdir");
    let project_file = fixture_dir.path().join("fixture.csproj");
    fs::write(
        &project_file,
        managed_fixture_project(FIXTURE_ASSEMBLY, &editor_dir, &generator_dll),
    )
    .expect("write fixture csproj");
    fs::write(fixture_dir.path().join("LargeErrorImporter.cs"), IMPORTER_SOURCE).expect("write fixture importer");
    dotnet_build(&project_file, fixture_dir.path(), &[]);

    let assembly_path = fixture_dir
        .path()
        .join(format!("bin/Debug/net10.0/{FIXTURE_ASSEMBLY}.dll"))
        .canonicalize()
        .expect("canonicalize fixture assembly");
    let assembly_sha256 = hash_file(&assembly_path).expect("hash fixture assembly");

    let sdk = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default()).expect("locate pinned dotnet SDK");
    let hostfxr = sdk.hostfxr_path().expect("locate hostfxr");
    let runtime = ManagedImporterRuntime::new(
        utf8(&hostfxr),
        utf8(&editor_dir),
        vec![
            ManagedImporterAssembly::new(utf8(&assembly_path), assembly_sha256)
                .expect("create managed importer assembly declaration"),
        ],
    )
    .expect("create managed importer runtime");

    let project = tempfile::tempdir().expect("create project tempdir");
    let project_root = project.path().canonicalize().expect("canonicalize project root");
    let assets = project_root.join("assets");
    fs::create_dir_all(&assets).expect("create assets dir");
    let source = assets.join("trigger.largeerr");
    fs::write(&source, b"trigger").expect("write source");

    let initialization = WorkerInitialization::new(
        "acacia-test-engine",
        ImportTarget::default(),
        vec!["acacia-core".to_owned()],
        Vec::new(),
    )
    .expect("create worker initialization")
    .with_managed_importers(runtime);

    let service = start_project_import_service_fixture(
        &project_root,
        &support::fixture_worker_path(),
        &initialization,
        WorkerPoolConfig::default(),
    )
    .expect("start worker service with managed importer");

    let failure = service
        .import_file(&source)
        .expect_err("large managed error must reject the import");
    assert_eq!(failure.kind(), ImportFailureKind::ImporterRejected);
    assert!(
        failure.message().contains("tail-sentinel"),
        "expected full >1 MiB managed error message, got: {}",
        failure.message()
    );
}

fn managed_editor_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let workspace = workspace_root();
        dotnet_build(
            &workspace.join("dotnet/Acacia/Editor/Acacia.Editor.csproj"),
            &workspace,
            &["-p:AcaciaEditor=true"],
        );
        let dir = workspace.join("target/dotnet/bin/Acacia.Editor/Debug/net10.0");
        dir.canonicalize().expect("canonical managed editor directory")
    })
    .clone()
}

fn source_generator_dll() -> PathBuf {
    static DLL: OnceLock<PathBuf> = OnceLock::new();
    DLL.get_or_init(|| {
        let workspace = workspace_root();
        dotnet_build(
            &workspace.join("dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj"),
            &workspace,
            &[],
        );
        workspace.join("target/dotnet/bin/Acacia.SourceGenerator/Debug/netstandard2.0/Acacia.SourceGenerator.dll")
    })
    .clone()
}

fn managed_fixture_project(assembly_name: &str, editor_dir: &Path, generator_dll: &Path) -> String {
    let mut references: Vec<String> = fs::read_dir(editor_dir)
        .expect("read managed editor directory")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension().is_some_and(|extension| extension == "dll")
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("Acacia."))
        })
        .map(|path| {
            let name = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .expect("UTF-8 assembly name")
                .to_owned();
            format!(
                "    <Reference Include=\"{name}\">\n      \
                 <HintPath>{}</HintPath>\n      \
                 <Private>false</Private>\n    </Reference>",
                path.display()
            )
        })
        .collect();
    references.sort();

    format!(
        "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    \
         <TargetFramework>net10.0</TargetFramework>\n    \
         <AssemblyName>{assembly_name}</AssemblyName>\n    \
         <RootNamespace>Fixture.Import</RootNamespace>\n    \
         <Nullable>enable</Nullable>\n    \
         <ImplicitUsings>enable</ImplicitUsings>\n    \
         <GenerateDocumentationFile>false</GenerateDocumentationFile>\n  \
         </PropertyGroup>\n  <ItemGroup>\n{}\n    <Analyzer Include=\"{}\" />\n  </ItemGroup>\n</Project>\n",
        references.join("\n"),
        generator_dll.display()
    )
}

fn dotnet_build(project: &Path, working_directory: &Path, properties: &[&str]) {
    let sdk = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default()).expect("locate pinned dotnet SDK");
    let output = sdk
        .command_in(working_directory)
        .arg("build")
        .arg(project)
        .args(["-c", "Debug", "--nologo"])
        .args(properties)
        .env("MSBUILDDISABLENODEREUSE", "1")
        .env("DOTNET_CLI_UI_LANGUAGE", "en-US")
        .output()
        .expect("run pinned dotnet CLI");
    assert!(
        output.status.success(),
        "building {} failed ({}):\n{}\n{}",
        project.display(),
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("crate directory sits two levels under workspace root")
        .to_path_buf()
}

fn utf8(path: &Path) -> String {
    path.to_str()
        .unwrap_or_else(|| panic!("{} must be UTF-8", path.display()))
        .to_owned()
}
