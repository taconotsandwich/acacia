//! A C# `[AssetImporter]`, built from real source with the pinned SDK, runs in
//! the import worker through the project import pipeline.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use acacia_asset::{AssetKey, ImportTarget, ImporterImplementation, Sha256Digest, hash_file};
use acacia_core::AssetId;
use acacia_import_protocol::{ManagedImporterAssembly, ManagedImporterRuntime, WorkerInitialization};

use crate::action_cache::ActionCacheTransport;
use crate::pipeline::ImportPipeline;
use crate::registry::ImporterRegistry;
use crate::test_support::fixture_worker_path;

mod analyze;
mod data_assets;
mod identity;
mod progress_cancel;
mod settings;

/// The assembly the fixture importer is built as. Its lowercase name is the
/// importer's package.
const FIXTURE_ASSEMBLY: &str = "csv_table_importer_fixture";

/// The fixture importer, kept beside this module as real C#.
const IMPORTER_SOURCE: &str = include_str!("csv_table_importer.cs");

const TABLE: &str = "name,qty\napple,3\npear,5\n";

#[test]
fn managed_importer_runs_in_the_worker_and_writes_its_main_artifact() {
    let importer = ImporterFixture::build(1);
    let project = Project::new();
    let mut pipeline = project.pipeline(&importer);

    let outcome = pipeline
        .import_file(&project.source)
        .expect("import the table through the managed importer");

    assert!(outcome.executed, "the first import must run the importer");
    assert_eq!(outcome.importer_id, "acme.csv-table");
    assert_eq!(read_output(&pipeline, outcome.asset_id), "rows=2 version=1");
    let header = outcome
        .artifacts
        .iter()
        .find(|artifact| artifact.subasset.as_deref() == Some("header"))
        .expect("the importer adds a `header` sub-asset");
    assert_eq!(read_output(&pipeline, header.asset_id), "name,qty");
    let record = pipeline
        .manifest()
        .get(&project.source_key())
        .expect("the import is recorded");
    assert_eq!(
        record.action.importer().implementation(),
        &ImporterImplementation::Managed {
            assembly_sha256: importer.sha256.clone()
        }
    );

    pipeline.shutdown().expect("stop the import worker");
}

#[test]
fn editor_only_apis_throw_in_the_worker_and_leave_it_usable() {
    let importer = ImporterFixture::build_source(1, include_str!("worker_editor_api_importer.cs"));
    let project = Project::new();
    let mut pipeline = project.pipeline(&importer);

    for operation in ["windows", "selection", "scene"] {
        write(&project.source, operation);
        let failure = pipeline
            .import_file(&project.source)
            .expect_err("an editor-only API must throw inside the worker");
        assert_eq!(failure.kind(), crate::ImportFailureKind::ImporterRejected);
        assert!(
            failure.message().contains("EditorBridgeUnavailableException"),
            "{operation}: {failure}"
        );
        assert!(
            failure.message().contains("editor bridge has not been installed"),
            "{operation}: {failure}"
        );
        assert!(pipeline.manifest().get(&project.source_key()).is_none());
    }

    write(&project.source, "valid");
    let outcome = pipeline
        .import_file(&project.source)
        .expect("the worker remains usable after rejecting editor-only API calls");
    assert!(outcome.executed);
    assert_eq!(read_output(&pipeline, outcome.asset_id), "worker survived");
    pipeline.shutdown().expect("stop the import worker");
}

#[test]
fn importer_version_change_reimports() {
    let first = ImporterFixture::build(1);
    let second = ImporterFixture::build(2);
    let project = Project::new();

    let mut pipeline = project.pipeline(&first);
    let imported = pipeline.import_file(&project.source).expect("import with version 1");
    pipeline.save_state().expect("commit the version 1 import");
    pipeline.shutdown().expect("stop the version 1 worker");
    drop(pipeline);

    let mut pipeline = project.pipeline(&second);
    pipeline.load_state().expect("load the version 1 import");
    assert_eq!(
        pipeline.stale_assets().expect("check the import for staleness"),
        vec![imported.asset_id],
        "a new importer version must make its assets stale"
    );
    let reimported = pipeline.import_file(&project.source).expect("reimport with version 2");

    assert_eq!(reimported.asset_id, imported.asset_id);
    assert!(reimported.executed, "the reimport must run the importer");
    let record = pipeline
        .manifest()
        .get(&project.source_key())
        .expect("the reimport is recorded");
    assert_eq!(record.action.importer().algorithm_version(), "2");
    assert_eq!(read_output(&pipeline, reimported.asset_id), "rows=2 version=2");
    assert!(
        pipeline
            .stale_assets()
            .expect("check the reimport for staleness")
            .is_empty(),
        "nothing is stale after the reimport"
    );

    pipeline.shutdown().expect("stop the version 2 worker");
}

/// A project holding one CSV table.
pub(super) struct Project {
    _root: tempfile::TempDir,
    pub(super) root: PathBuf,
    pub(super) source: PathBuf,
}

impl Project {
    pub(super) fn new() -> Self {
        let root = tempfile::tempdir().expect("create the project directory");
        let path = root.path().canonicalize().expect("canonical project directory");
        let assets = path.join("assets");
        fs::create_dir_all(&assets).expect("create the asset directory");
        let source = assets.join("table.csv");
        write(&source, TABLE);
        Self {
            _root: root,
            root: path,
            source,
        }
    }

    pub(super) fn source_key(&self) -> AssetKey {
        AssetKey::project("assets/table.csv").expect("the table's source key")
    }

    /// A pipeline whose worker hosts `importer` beside the built-in importers.
    pub(super) fn pipeline(&self, importer: &ImporterFixture) -> ImportPipeline {
        self.pipeline_with_cache(importer, None)
    }

    pub(super) fn initialization(&self, importer: &ImporterFixture, extra_packages: &[&str]) -> WorkerInitialization {
        let sdk = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default())
            .expect("the pinned .NET SDK must be available to host the managed importer");
        let hostfxr = sdk.hostfxr_path().expect("locate the pinned SDK's hostfxr");
        let runtime = ManagedImporterRuntime::new(
            utf8(&hostfxr),
            utf8(&managed_editor_dir()),
            vec![
                ManagedImporterAssembly::new(utf8(&importer.path), importer.sha256.clone())
                    .expect("the fixture assembly declaration"),
            ],
        )
        .expect("the managed importer runtime");
        let mut packages = vec!["acacia-core".to_string()];
        packages.extend(extra_packages.iter().map(|package| (*package).to_string()));
        WorkerInitialization::new("acacia-test-engine", ImportTarget::default(), packages)
            .expect("the worker initialization")
            .with_managed_importers(runtime)
    }

    pub(super) fn registry(&self, importer: &ImporterFixture) -> ImporterRegistry {
        let initialization = self.initialization(importer, &[]);
        ImporterRegistry::start_worker(
            &fixture_worker_path(),
            &initialization,
            crate::ImportPreparationControl::default(),
        )
        .expect("start the import worker with the managed importer")
    }

    pub(super) fn single_worker_registry(
        &self,
        importer: &ImporterFixture,
        extra_packages: &[&str],
    ) -> ImporterRegistry {
        let initialization = self.initialization(importer, extra_packages);
        let config = crate::worker::WorkerPoolConfig::new(
            std::num::NonZeroUsize::MIN,
            std::time::Duration::from_secs(30),
            std::time::Duration::from_secs(30),
            std::time::Duration::from_secs(60),
            std::time::Duration::from_secs(5),
        )
        .expect("valid single-worker pool config");
        ImporterRegistry::start_worker_with_config(
            &fixture_worker_path(),
            &initialization,
            config,
            crate::ImportPreparationControl::default(),
        )
        .expect("start single-worker import worker with managed importer")
    }

    pub(super) fn pipeline_with_cache(
        &self,
        importer: &ImporterFixture,
        action_cache: Option<Arc<dyn ActionCacheTransport>>,
    ) -> ImportPipeline {
        ImportPipeline::with_importer_registry(&self.root, self.registry(importer), action_cache)
    }
}

/// The fixture importer built at one version, with the digest the worker is
/// told to expect.
pub(super) struct ImporterFixture {
    pub(super) _dir: tempfile::TempDir,
    pub(super) path: PathBuf,
    pub(super) sha256: Sha256Digest,
}

impl ImporterFixture {
    /// The project lives outside the workspace so the workspace's
    /// `Directory.Build.props` does not apply to it.
    pub(super) fn build(version: u32) -> Self {
        Self::build_source(version, IMPORTER_SOURCE)
    }

    pub(super) fn build_source(version: u32, source: &str) -> Self {
        let dir = tempfile::tempdir().expect("create the C# fixture project directory");
        let project = dir.path().join("fixture.csproj");
        write(&project, &fixture_project(&managed_editor_dir()));
        write(&dir.path().join("CsvTableImporter.cs"), source);
        write(
            &dir.path().join("FixtureVersion.cs"),
            &format!(
                "namespace Fixture.Import;\n\ninternal static class FixtureVersion\n{{\n    \
                 public const string Value = \"{version}\";\n}}\n"
            ),
        );
        dotnet_build(&project, dir.path(), &[]);

        let path = dir
            .path()
            .join(format!("bin/Debug/net10.0/{FIXTURE_ASSEMBLY}.dll"))
            .canonicalize()
            .expect("the C# fixture build must produce its assembly");
        let sha256 = hash_file(&path).expect("hash the fixture assembly");
        Self {
            _dir: dir,
            path,
            sha256,
        }
    }
}

/// The managed editor build the worker hosts, rebuilt once per test run so it
/// carries this tree's bootstrap.
pub(super) fn managed_editor_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let workspace = workspace_root();
        dotnet_build(
            &workspace.join("dotnet/Acacia/Editor/Acacia.Editor.csproj"),
            &workspace,
            &["-p:AcaciaEditor=true"],
        );
        let dir = workspace.join("target/dotnet/bin/Acacia.Editor/Debug/net10.0");
        for file in ["Acacia.Editor.dll", "Acacia.Editor.runtimeconfig.json"] {
            assert!(
                dir.join(file).is_file(),
                "the managed editor build must produce {}",
                dir.join(file).display()
            );
        }
        dir.canonicalize().expect("canonical managed editor directory")
    })
    .clone()
}

fn fixture_project(editor_dir: &Path) -> String {
    let mut references: Vec<String> = fs::read_dir(editor_dir)
        .expect("read the managed editor directory")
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
                .expect("managed assembly names are UTF-8")
                .to_string();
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
         <AssemblyName>{FIXTURE_ASSEMBLY}</AssemblyName>\n    \
         <RootNamespace>Fixture.Import</RootNamespace>\n    \
         <Nullable>enable</Nullable>\n    \
         <ImplicitUsings>enable</ImplicitUsings>\n    \
         <GenerateDocumentationFile>false</GenerateDocumentationFile>\n  \
         </PropertyGroup>\n  <ItemGroup>\n{}\n    <Analyzer Include=\"{}\" />\n  </ItemGroup>\n</Project>\n",
        references.join("\n"),
        source_generator_dll().display()
    )
}

/// The source generator, built once per test run so the fixture lists its
/// importer through the generator this tree has.
pub(super) fn source_generator_dll() -> PathBuf {
    static DLL: OnceLock<PathBuf> = OnceLock::new();
    DLL.get_or_init(|| {
        let workspace = workspace_root();
        dotnet_build(
            &workspace.join("dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj"),
            &workspace,
            &[],
        );
        let dll =
            workspace.join("target/dotnet/bin/Acacia.SourceGenerator/Debug/netstandard2.0/Acacia.SourceGenerator.dll");
        assert!(
            dll.is_file(),
            "the source generator build must produce {}",
            dll.display()
        );
        dll
    })
    .clone()
}

pub(super) fn dotnet_build(project: &Path, working_directory: &Path, properties: &[&str]) {
    let sdk = acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default())
        .expect("the pinned .NET SDK must be available to build the C# fixture");
    let output = sdk
        .command_in(working_directory)
        .arg("build")
        .arg(project)
        .args(["-c", "Debug", "--nologo"])
        .args(properties)
        .env("MSBUILDDISABLENODEREUSE", "1")
        .env("DOTNET_CLI_UI_LANGUAGE", "en-US")
        .output()
        .expect("run the pinned dotnet CLI");
    assert!(
        output.status.success(),
        "building {} failed ({}):\n{}\n{}",
        project.display(),
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

pub(super) fn read_output(pipeline: &ImportPipeline, asset_id: AssetId) -> String {
    let path = pipeline
        .output_path(asset_id)
        .expect("resolve the import output")
        .expect("the import output exists");
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("the crate directory sits two levels under the workspace root")
        .to_path_buf()
}

fn utf8(path: &Path) -> String {
    path.to_str()
        .unwrap_or_else(|| panic!("{} must be UTF-8", path.display()))
        .to_string()
}

pub(super) fn write(path: &Path, contents: &str) {
    fs::write(path, contents).unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
}

#[test]
fn buffer_len_reports_slice_byte_count() {
    assert_eq!(super::buffer_len(b"ab"), Ok(2));
}
