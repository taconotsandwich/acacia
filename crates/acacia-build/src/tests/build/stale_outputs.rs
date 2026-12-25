use super::*;
use acacia_asset::{ImportTarget, ProjectImportStore, Sha256Digest};
use acacia_core::AssetId;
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
    imported_project_with_packages(import_cache_retry, &["acacia-ui"], sources)
}

/// [`imported_project`] with the engine `packages` the project enables.
fn imported_project_with_packages(
    import_cache_retry: Option<ImportCacheRetry>,
    packages: &[&str],
    sources: &[(&str, &str)],
) -> (tempfile::TempDir, BuildContext, ProjectImportService) {
    let project = tempfile::tempdir().unwrap();
    let enabled = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        project.path().join("acacia.toml"),
        format!(
            "[project]\nname = \"stale-outputs\"\n[engine]\nversion = \"0.1.0\"\n\
             [engine.packages]\nenabled = [{enabled}]\n"
        ),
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

/// The id of the source at `path`.
fn source_id(project_root: &Path, path: &str) -> AssetId {
    let store = ProjectImportStore::open(project_root).unwrap();
    store.registry().lookup_by_path(path).unwrap().id()
}

/// Replace the published output of `path` with `bytes` under the same import
/// action, as an engine that wrote another shape would have left it, and
/// return the digest of the bytes.
fn make_output_stale(project_root: &Path, target: &ImportTarget, path: &str, bytes: &[u8]) -> Sha256Digest {
    make_output_stale_by_id(project_root, target, source_id(project_root, path), bytes)
}

/// [`make_output_stale`] for the output `id`, a source's or a subasset's.
fn make_output_stale_by_id(project_root: &Path, target: &ImportTarget, id: AssetId, bytes: &[u8]) -> Sha256Digest {
    let store = ProjectImportStore::open(project_root).unwrap();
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
    let output = record.outputs.iter_mut().find(|output| output.asset_id == id).unwrap();
    output.object_sha256 = stale.clone();
    write.manifest_mut(target).upsert(record).unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();
    stale
}

fn published_output(project_root: &Path, target: &ImportTarget, path: &str) -> (Sha256Digest, Vec<u8>) {
    published_output_by_id(project_root, target, source_id(project_root, path))
}

fn published_output_by_id(project_root: &Path, target: &ImportTarget, id: AssetId) -> (Sha256Digest, Vec<u8>) {
    let store = ProjectImportStore::open(project_root).unwrap();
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

#[cfg(feature = "acacia-animation3d")]
#[test]
fn the_skin_type_name_is_the_skin_assets() {
    use acacia_core::Asset;

    assert_eq!(
        crate::build::stale_outputs::SKIN_TYPE_NAME,
        acacia_animation3d::Skin3D::TYPE_NAME
    );
}

#[cfg(all(feature = "acacia-animation3d", feature = "acacia-import-gltf"))]
#[test]
fn a_skin_baked_with_four_joints_a_vertex_is_imported_again_from_source() {
    const SKINNED: &str = "assets/models/skinned.gltf";
    let gltf = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia-gltf/tests/fixtures/SimpleSkinEmbedded.gltf"),
    )
    .unwrap();
    let (project, ctx, service) =
        imported_project_with_packages(None, &["acacia-animation3d", "acacia-import-gltf"], &[(SKINNED, &gltf)]);
    let target = ctx.import_target().unwrap();
    let skin = {
        let store = ProjectImportStore::open(project.path()).unwrap();
        store
            .manifest(&target)
            .unwrap()
            .all_records()
            .flat_map(|record| record.outputs.iter())
            .find(|output| output.type_name == crate::build::stale_outputs::SKIN_TYPE_NAME)
            .expect("the model imports a skin")
            .asset_id
    };
    // The shape an engine with four joints a vertex wrote: the skeleton, each
    // vertex's four joints then four weights, and the bind correction.
    let four_joints = acacia_binary::typed_payload::encode(
        crate::build::stale_outputs::SKIN_TYPE_NAME,
        &(
            AssetId::new(),
            vec![([0_u16, 1, 0, 0], [0.5_f32, 0.5, 0.0, 0.0]); 4],
            Vec::<[f32; 16]>::new(),
        ),
    )
    .unwrap();
    let stale = make_output_stale_by_id(project.path(), &target, skin, &four_joints);

    step_reimport_undecodable_outputs(&ctx, &service).unwrap();

    let (digest, bytes) = published_output_by_id(project.path(), &target, skin);
    assert_ne!(digest, stale);
    let fresh =
        acacia_animation3d::asset_codec::decode::<acacia_animation3d::Skin3D>(&bytes).expect("the fresh skin decodes");
    assert!(acacia_animation3d::engine::skin_influences(&fresh).vertex_count() > 0);
    service.shutdown().unwrap();
}
