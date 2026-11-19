//! A running game takes the imports the editor publishes while it runs: Play
//! mounts the generation it entered with, and a refresh mounts the newest.

use super::*;

use acacia_asset::{
    AssetKey, AssetRegistry, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImportTarget,
    ImporterActionIdentity, ImporterImplementation, ImporterSettings, ManifestOutput,
    ProjectImportStore,
};
use acacia_core::AssetId;

const HUD_PATH: &str = "assets/ui/hud.html";

/// The bytes an import writes for `markup`. Play mounts the compiled document
/// the importer staged, so the fixture stages exactly that.
pub(super) fn compiled_ui_document(markup: &str) -> Vec<u8> {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[])
        .expect("the engine's own authoring surface merges");
    acacia_ui_compiler::compile_ui_document(HUD_PATH, markup, &manifest)
        .unwrap_or_else(|errors| panic!("fixture markup must compile:\n{errors}"))
        .to_bytes()
}

/// Put `markup` on disk and publish it as the import of document `id` that
/// Play will find.
pub(super) fn publish_ui_document(project: &Path, id: AssetId, markup: &str) {
    let source = project.join(HUD_PATH);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, markup).unwrap();
    let type_name = "acacia.uicore.compileduidocument";
    let target = ImportTarget::editor();
    let mut write = ProjectImportStore::begin_write(project).unwrap();
    *write.registry_mut() = AssetRegistry::from_toml(&format!(
        "schema = 1\n\n[[assets]]\nid = \"{id}\"\npath = \"{HUD_PATH}\"\nkey = \"project://{HUD_PATH}\"\ntype_name = \"{type_name}\"\n\n[assets.importer]\nimporter_id = \"ui-document\"\n\n[assets.importer.settings]\n"
    ))
    .unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join(format!("{id}.uidocdata"));
    std::fs::write(&staged, compiled_ui_document(markup)).unwrap();
    let prepared = savepoint.prepare(std::slice::from_ref(&staged)).unwrap();
    let object_sha256 = prepared.outputs().next().unwrap().object_sha256().clone();
    let action = ImportActionIdentity::new(
        ImportPrimaryInput::new(
            id,
            AssetKey::project(HUD_PATH).unwrap(),
            acacia_asset::hash_file(&source).unwrap(),
        )
        .unwrap(),
        Vec::new(),
        Vec::new(),
        ImporterSettings::empty(),
        target.clone(),
        ImporterActionIdentity::new(
            "ui-document",
            "v1",
            "v1",
            "acacia-ui",
            "acacia-test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap(),
    )
    .unwrap();
    write
        .manifest_mut(&target)
        .upsert(ImportRecord {
            action,
            outputs: vec![ManifestOutput {
                asset_id: id,
                subasset: None,
                type_name: type_name.to_string(),
                object_sha256,
                dependencies: Vec::new(),
            }],
        })
        .unwrap();
    write.publish_savepoint(prepared).unwrap();
    write.commit().unwrap();
}

fn hud(element: &str) -> String {
    format!("<!doctype html><html><body><div id=\"{element}\">Score</div></body></html>")
}

/// The element ids the running game's one canvas holds, of those asked about.
fn shown(backend: &RuntimePlayBackend, elements: &[&str]) -> Vec<String> {
    let snapshots = backend.ui_canvas_snapshots().unwrap();
    let [snapshot] = snapshots.as_slice() else {
        return Vec::new();
    };
    let mut mirrored = acacia_ui::MountedUiInstance::new(
        Arc::new(
            acacia_ui::CompiledUiDocument::from_bytes(&compiled_ui_document(
                "<html><body></body></html>",
            ))
            .unwrap(),
        ),
        None,
    );
    acacia_ui::snapshot::restore(&mut mirrored, &snapshot.presentation).unwrap();
    elements
        .iter()
        .filter(|element| mirrored.element_handle(element).is_some())
        .map(|element| (*element).to_owned())
        .collect()
}

fn step_until_shown(backend: &mut RuntimePlayBackend, element: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        backend.step(1).unwrap();
        if shown(backend, &["first", "second"]) == [element] {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the canvas never showed {element}: {:?}",
            shown(backend, &["first", "second"])
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn a_running_canvas_shows_its_document_once_it_is_imported_again() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-ui"], "");
    let id = AssetId::new();
    publish_ui_document(project.path(), id, &hud("first"));
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&ui_canvas_world(id), project.path()).unwrap();
    step_until_shown(&mut backend, "first");

    publish_ui_document(project.path(), id, &hud("second"));
    for _ in 0..10 {
        backend.step(1).unwrap();
    }
    assert_eq!(
        shown(&backend, &["first", "second"]),
        ["first"],
        "Play holds the generation it entered with until it is refreshed"
    );

    backend.refresh_imports().unwrap();
    step_until_shown(&mut backend, "second");
    backend.exit().unwrap();
}

#[test]
fn a_backend_with_no_session_has_no_imports_to_refresh() {
    let mut backend = RuntimePlayBackend::new();
    assert!(matches!(
        backend.refresh_imports(),
        Err(PlayError::NotActive)
    ));
}
