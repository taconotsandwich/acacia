use super::*;
use acacia_asset::{ImportTarget, ProjectImportStore, Sha256Digest};
use acacia_import::ProjectImportService;
use acacia_project::manifest::ImportCacheRetry;

use crate::build::stale_outputs::step_reimport_undecodable_outputs;

const HUD: &str = "assets/ui/hud.html";

/// A project with one UI document, imported for a Linux build, with the
/// context that builds it and the build's import service.
fn imported_ui_project(
    import_cache_retry: Option<ImportCacheRetry>,
) -> (tempfile::TempDir, BuildContext, ProjectImportService) {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"stale-outputs\"\n[engine]\nversion = \"0.1.0\"\n\
         [engine.packages]\nenabled = [\"acacia-ui\"]\n",
    )
    .unwrap();
    std::fs::create_dir_all(project.path().join("assets/ui")).unwrap();
    std::fs::write(project.path().join(HUD), "<html><body><p>Score</p></body></html>").unwrap();
    let mut ctx = BuildContext::new(project.path(), BuildProfile::Dev, TargetPlatform::Linux).unwrap();
    ctx.import_cache_retry = import_cache_retry;
    let service = assets::project_import_service_with_worker(&ctx, Some(fixture_import_worker_path())).unwrap();
    assets::step_import(&ctx, &service).unwrap();
    (project, ctx, service)
}

/// Replace the published output of `path` with `bytes` under the same import
/// action, as an engine that wrote another shape would have left it, and
/// return the digest of the bytes.
fn make_output_stale(project_root: &Path, target: &ImportTarget, path: &str, bytes: &[u8]) -> Sha256Digest {
    let store = ProjectImportStore::open(project_root).unwrap();
    let id = store.registry().lookup_by_path(path).unwrap().id();
    let mut record = store
        .manifest(target)
        .and_then(|manifest| manifest.record_for_output(id))
        .unwrap()
        .clone();
    drop(store);
    let mut write = ProjectImportStore::begin_write(project_root).unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join("stale.bin");
    std::fs::write(&staged, bytes).unwrap();
    let prepared = savepoint.prepare(&[staged]).unwrap();
    let stale = prepared.outputs().next().unwrap().object_sha256().clone();
    record.outputs[0].object_sha256 = stale.clone();
    write.manifest_mut(target).upsert(record).unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();
    stale
}

fn published_output(project_root: &Path, target: &ImportTarget, path: &str) -> (Sha256Digest, Vec<u8>) {
    let store = ProjectImportStore::open(project_root).unwrap();
    let id = store.registry().lookup_by_path(path).unwrap().id();
    let digest = store
        .manifest(target)
        .and_then(|manifest| manifest.output(id))
        .unwrap()
        .object_sha256
        .clone();
    (digest, store.read_output(target, id).unwrap().unwrap())
}

#[test]
fn a_ui_document_that_does_not_decode_is_imported_again_from_source() {
    let (project, ctx, service) = imported_ui_project(None);
    let target = ctx.import_target().unwrap();
    let stale = make_output_stale(project.path(), &target, HUD, b"compiled by an older engine");

    step_reimport_undecodable_outputs(&ctx, &service).unwrap();

    let (digest, bytes) = published_output(project.path(), &target, HUD);
    assert_ne!(digest, stale);
    acacia_ui_core::CompiledUiDocument::from_bytes(&bytes).expect("the fresh document decodes");
    service.shutdown().unwrap();
}

#[test]
fn a_ui_document_that_does_not_decode_stays_when_the_retry_is_off() {
    let (project, ctx, service) = imported_ui_project(Some(ImportCacheRetry::Off));
    let target = ctx.import_target().unwrap();
    let stale = make_output_stale(project.path(), &target, HUD, b"compiled by an older engine");

    step_reimport_undecodable_outputs(&ctx, &service).unwrap();

    assert_eq!(
        published_output(project.path(), &target, HUD),
        (stale, b"compiled by an older engine".to_vec())
    );
    service.shutdown().unwrap();
}
