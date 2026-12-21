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
    imported_project(
        import_cache_retry,
        &[(HUD, "<!DOCTYPE html><html><body><p>Score</p></body></html>")],
    )
}

/// A project with `sources`, each a path and its text, imported for a Linux
/// build, with the context that builds it and the build's import service.
fn imported_project(
    import_cache_retry: Option<ImportCacheRetry>,
    sources: &[(&str, &str)],
) -> (tempfile::TempDir, BuildContext, ProjectImportService) {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"stale-outputs\"\n[engine]\nversion = \"0.1.0\"\n\
         [engine.packages]\nenabled = [\"acacia-ui\"]\n",
    )
    .unwrap();
    for (path, text) in sources {
        let path = project.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let mut ctx = BuildContext::new(
        project.path(),
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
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
    acacia_ui_core::UINodeDocument::from_node_bytes(&bytes).expect("the fresh document decodes");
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

#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
const SPARKS: &str = "assets/effects/sparks.acaciadata";

#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
fn decode_effect(bytes: &[u8]) -> Result<acacia_vfx::ParticleEffect, String> {
    let value = acacia_binary::binary_value::decode(bytes).map_err(|error| error.to_string())?;
    acacia_vfx::decode_effect(value).map_err(|error| error.to_string())
}

#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
#[test]
fn a_particle_effect_that_does_not_decode_is_imported_again_from_source() {
    let (project, ctx, service) = imported_project(
        None,
        &[(
            SPARKS,
            &format!(
                "type = \"acacia.vfx.particleeffect\"\nschema = {}\n\n[lifecycle]\nmax_particles = 64\n",
                acacia_vfx::CURRENT_SCHEMA,
            ),
        )],
    );
    let target = ctx.import_target().unwrap();
    let stale = make_output_stale(project.path(), &target, SPARKS, b"baked by an older engine");

    step_reimport_undecodable_outputs(&ctx, &service).unwrap();

    let (digest, bytes) = published_output(project.path(), &target, SPARKS);
    assert_ne!(digest, stale);
    let effect = decode_effect(&bytes).expect("the fresh effect decodes");
    assert_eq!(acacia_vfx::engine::effect::lifecycle(&effect).max_particles, 64);
    service.shutdown().unwrap();
}

#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
#[test]
fn an_output_that_fails_again_after_the_retry_fails_the_build_with_both_errors() {
    let (project, ctx, service) = imported_project(
        None,
        &[(
            SPARKS,
            &format!(
                "type = \"acacia.vfx.particleeffect\"\nschema = {}\n\n[lifecycle]\nmax_particles = \"many\"\n",
                acacia_vfx::CURRENT_SCHEMA,
            ),
        )],
    );
    let target = ctx.import_target().unwrap();
    let (first, bytes) = published_output(project.path(), &target, SPARKS);
    let first_error = decode_effect(&bytes).expect_err("the source itself does not describe an effect");

    let error = step_reimport_undecodable_outputs(&ctx, &service)
        .expect_err("an output that still does not decode fails the build");
    assert!(
        matches!(
            error,
            BuildError::Assets(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::AssetBuildError::UndecodableOutputAfterReimport {
                        path,
                        source: crate::error::StaleOutputDecodeError::ParticleEffect(_),
                        first_attempt,
                    } if path == SPARKS && *first_attempt == first_error
                )
        ),
        "unexpected error: {error:?}"
    );
    assert_eq!(published_output(project.path(), &target, SPARKS).0, first);
    service.shutdown().unwrap();
}
