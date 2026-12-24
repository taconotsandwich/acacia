use std::sync::{Arc, atomic::AtomicBool};

use acacia_editor_protocol::jobs::{JobStatus, JobStore};
use acacia_import_cli::ImportCliError;
use serde_json::{Value, json};

use super::*;
use crate::routes::{self, RouteReply};

fn project() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = 'imported'\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    project
}

fn call(project: &Path, arguments: Value) -> Result<RouteReply, CliError> {
    routes::run(api::PROJECT_IMPORT, Some(project), arguments, Arc::default(), None)
}

fn import_error(error: &CliError) -> &ImportCliError {
    match error {
        CliError::ImportCli(error) => error,
        error => panic!("{error}"),
    }
}

fn failure(project: &Path, arguments: Value) -> CliError {
    call(project, arguments).unwrap().error.expect("the import fails")
}

#[test]
fn an_import_without_assets_fails_whatever_it_imports() {
    let project = project();
    for arguments in [json!({}), json!({"paths":["assets/a.png"]})] {
        let error = failure(project.path(), arguments);
        assert!(
            matches!(import_error(&error), ImportCliError::MissingAssetsDirectory { .. }),
            "{error}"
        );
    }
}

#[test]
fn paths_outside_the_assets_folder_are_refused() {
    let project = project();
    std::fs::create_dir(project.path().join("assets")).unwrap();
    for path in [
        "notes.txt",
        "assets",
        "assets/",
        "assets/../acacia.toml",
        "/assets/a.png",
        "assets//a.png/..",
    ] {
        let error = failure(project.path(), json!({"paths":[path]}));
        assert!(
            matches!(import_error(&error), ImportCliError::AssetPathOutsideAssets { .. }),
            "{path}: {error}"
        );
    }
}

#[test]
fn a_source_takes_no_paths_and_a_force_takes_paths() {
    let project = project();
    for arguments in [
        json!({"source":"model.glb","paths":["assets/a.png"]}),
        json!({"paths":[]}),
        json!({"force":true}),
        json!({"source":"model.glb","force":true}),
    ] {
        let error = failure(project.path(), arguments.clone());
        assert!(matches!(error, CliError::ImportSelection), "{arguments}: {error}");
    }
}

#[test]
fn an_import_that_is_cancelled_before_it_starts_ends_cancelled() {
    let project = project();
    std::fs::create_dir(project.path().join("assets")).unwrap();
    let reply = routes::run(
        api::PROJECT_IMPORT,
        Some(project.path()),
        json!({}),
        Arc::new(AtomicBool::new(true)),
        None,
    )
    .unwrap();
    assert!(matches!(reply.error, Some(CliError::Cancelled)));
    let job = JobStore::read(project.path(), reply.job_id.unwrap().as_str()).unwrap();
    assert_eq!(job.status, JobStatus::Cancelled);
    assert!(job.cancellation_requested);
}

/// A C# importer for `.wiring` sources, editor-only as every project's
/// importers are.
#[cfg(feature = "scripting")]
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

/// Put the fixture import worker where an import in this process looks for
/// the worker it starts: beside the running executable. A worker hashes its
/// own executable as it starts, so one already in place is left there.
#[cfg(feature = "scripting")]
fn stage_import_worker() {
    static STAGING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _staging = STAGING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let source = std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
        .expect("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the exact fixture worker");
    let destination = acacia_paths::install::InstallLayout::current()
        .expect("locate the acacia-cli test executable")
        .tool(acacia_paths::install::Tool::ImportWorker);
    if std::fs::read(&destination).is_ok_and(|staged| std::fs::read(&source).is_ok_and(|wanted| wanted == staged)) {
        return;
    }
    let staging = destination.with_extension("staging");
    std::fs::copy(&source, &staging).unwrap();
    std::fs::rename(&staging, &destination).unwrap();
}

/// A project of C# scripts whose entry project holds `script` as `file`.
#[cfg(feature = "scripting")]
fn csharp_project(name: &str, file: &str, script: &str) -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        format!(
            "[project]\nname = \"{name}\"\n[engine]\nversion = \"0.1.0\"\n\
             [engine.packages]\nenabled = [\"acacia-script-cs\"]\n"
        ),
    )
    .unwrap();
    let csproj = acacia_project::scaffold::ensure_csproj(project.path(), name).unwrap();
    std::fs::write(csproj.with_file_name(file), script).unwrap();
    project
}

/// Every folder under `root` named `name`.
#[cfg(feature = "scripting")]
fn folders_named(root: &Path, name: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(folder) = pending.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                if path.file_name().is_some_and(|file_name| file_name == name) {
                    found.push(path.clone());
                }
                pending.push(path);
            }
        }
    }
    found
}

#[cfg(feature = "scripting")]
#[test]
fn an_import_with_no_editor_open_runs_the_projects_csharp_importer() {
    stage_import_worker();
    let project = csharp_project("csharp-importer", "WiringImporter.cs", WIRING_IMPORTER);
    std::fs::write(project.path().join("assets/table.wiring"), "table input").unwrap();
    let id = acacia_core::AssetId::new();
    let registry = format!(
        r#"schema = {schema}
[[assets]]
id = "{id}"
path = "assets/table.wiring"
key = "project://assets/table.wiring"
type_name = "{type_name}"
[assets.importer]
importer_id = "fixture.wiring"
[assets.importer.settings]
"#,
        schema = acacia_asset::REGISTRY_SCHEMA,
        type_name = acacia_asset::asset_type_for_path("assets/table.wiring"),
    );
    let mut write = acacia_asset::ProjectImportStore::begin_write(project.path()).unwrap();
    *write.registry_mut() = acacia_asset::AssetRegistry::from_toml(&registry).unwrap();
    write.commit().unwrap();

    let reply = call(project.path(), json!({})).unwrap();

    if let Some(error) = reply.error {
        panic!("the import did not run the project's C# importer: {error}");
    }
    let target = ImportTarget::for_role(&default_target(), ImportRole::Client).unwrap();
    let output = acacia_asset::ProjectImportStore::open(project.path())
        .unwrap()
        .read_output(&target, id)
        .unwrap()
        .expect("the import published the output of the bound source");
    assert_eq!(String::from_utf8(output).unwrap(), "table input imported");
    assert_eq!(
        folders_named(project.path(), "managed-importers").len(),
        1,
        "the import compiled the project's C# importers into the project's cache"
    );
}

#[cfg(feature = "scripting")]
#[test]
fn an_import_whose_assets_bind_no_csharp_importer_compiles_no_scripts() {
    stage_import_worker();
    let project = csharp_project("plain-scripts", "Mover.cs", "public sealed class Mover { }\n");

    let reply = call(project.path(), json!({})).unwrap();

    if let Some(error) = reply.error {
        panic!("the import failed: {error}");
    }
    assert_eq!(
        folders_named(project.path(), "managed-importers"),
        Vec::<PathBuf>::new(),
        "an import whose assets bind no C# importer compiles none"
    );
}

#[test]
fn the_import_route_refuses_what_its_spec_does_not_name() {
    let project = project();
    assert!(call(project.path(), json!({"settings":{}})).is_err());
    assert!(call(project.path(), json!({"paths":"assets/a.png"})).is_err());
    assert!(
        call(
            project.path(),
            json!({"role":"editor","target":"linux","paths":["assets/a.png"]})
        )
        .is_ok()
    );
}
