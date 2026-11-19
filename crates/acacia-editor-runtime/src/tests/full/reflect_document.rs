use super::*;

use acacia_asset::{
    AssetKey, AssetRegistry, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImportTarget,
    ImporterActionIdentity, ImporterImplementation, ImporterSettings, ManifestOutput,
    ProjectImportStore,
};
use acacia_audio::{AudioReflectSettings, AudioState};

const INVALID: &str = "type = \"acacia.audio.audioreflectsettings\"\nmax_order = 9\n";

fn file(level_db: f32) -> String {
    format!(
        "type = \"acacia.audio.audioreflectsettings\"\nenabled = true\nlevel_db = {level_db:?}\n"
    )
}

/// Put the file on disk and publish it as Play will find it. The bytes are the
/// document as written and unchecked, as an older import baked them, so Play's
/// own refusal shows.
fn publish(project: &Path, id: AssetId, text: &str) {
    let path = AudioReflectSettings::DOCUMENT_PATH;
    let source = project.join(path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, text).unwrap();
    let target = ImportTarget::editor();
    let type_name = "acacia.audio.audioreflectsettings";
    let mut write = ProjectImportStore::begin_write(project).unwrap();
    *write.registry_mut() = AssetRegistry::from_toml(&format!(
        "schema = 1\n\n[[assets]]\nid = \"{id}\"\npath = \"{path}\"\nkey = \"project://{path}\"\ntype_name = \"{type_name}\"\n\n[assets.importer]\nimporter_id = \"acaciadata\"\n\n[assets.importer.settings]\n"
    ))
    .unwrap();
    let savepoint = write.begin_savepoint().unwrap();
    let staged = savepoint.output_dir().join(format!("{id}.acaciadata"));
    let value: acacia_binary::Value = toml::from_str(text).unwrap();
    std::fs::write(
        &staged,
        acacia_binary::binary_value::encode(&value).unwrap(),
    )
    .unwrap();
    let prepared = savepoint.prepare(std::slice::from_ref(&staged)).unwrap();
    let object_sha256 = prepared.outputs().next().unwrap().object_sha256().clone();
    let action = ImportActionIdentity::new(
        ImportPrimaryInput::new(
            id,
            AssetKey::project(path).unwrap(),
            acacia_asset::hash_file(&source).unwrap(),
        )
        .unwrap(),
        Vec::new(),
        Vec::new(),
        ImporterSettings::empty(),
        target.clone(),
        ImporterActionIdentity::new(
            "acaciadata",
            "v1",
            "v1",
            "acacia-import",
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

/// Mount the project's imports again, which is how a changed file reaches a
/// running app. Play itself mounts once, on entering.
fn mount_again(backend: &mut RuntimePlayBackend, project: &Path) {
    acacia_loader::development::mount_project_imports(
        backend
            .session
            .as_mut()
            .unwrap()
            .app
            .world
            .resource_mut::<acacia_loader::AssetServer>(),
        Arc::new(ProjectImportStore::open(project).unwrap()),
        ImportTarget::editor(),
    )
    .unwrap();
}

fn step_until(backend: &mut RuntimePlayBackend, what: &str, done: impl Fn(&AudioState) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        backend.step(1).unwrap();
        let world = &backend.session.as_ref().unwrap().app.world;
        if done(&world.resource::<AudioState>()) {
            return;
        }
        assert!(std::time::Instant::now() < deadline, "never: {what}");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

fn is_at(audio: &AudioState, level_db: f32) -> bool {
    let settings = audio.reflection_settings();
    settings.enabled && settings.level_db == level_db
}

#[test]
fn play_reads_the_imported_file_and_holds_the_last_good_one() {
    let _turn = audio_output_turn();
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-audio"], "");
    let id = AssetId::new();
    publish(project.path(), id, &file(-6.0));
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&two_root_world(), project.path()).unwrap();
    step_until(&mut backend, "the file is read", |audio| is_at(audio, -6.0));

    publish(project.path(), id, INVALID);
    mount_again(&mut backend, project.path());
    step_until(&mut backend, "the refusal is said", |audio| {
        audio
            .reflection_settings_issue()
            .is_some_and(|issue| issue.contains("max_order: must be between 1 and 4"))
    });
    step_until(&mut backend, "the settings stay", |audio| {
        is_at(audio, -6.0)
    });

    publish(project.path(), id, &file(-12.0));
    mount_again(&mut backend, project.path());
    step_until(&mut backend, "the fixed file is read", |audio| {
        is_at(audio, -12.0) && audio.reflection_settings_issue().is_none()
    });
    backend.exit().unwrap();
}

#[test]
fn play_starts_on_the_defaults_when_the_file_is_invalid_and_recovers_when_it_is_fixed() {
    let _turn = audio_output_turn();
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-audio"], "");
    let id = AssetId::new();
    publish(project.path(), id, INVALID);
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&two_root_world(), project.path()).unwrap();
    step_until(&mut backend, "the refusal is said", |audio| {
        audio
            .reflection_settings_issue()
            .is_some_and(|issue| issue.contains("max_order: must be between 1 and 4"))
            && *audio.reflection_settings() == AudioReflectSettings::default()
    });

    publish(project.path(), id, &file(-6.0));
    mount_again(&mut backend, project.path());
    step_until(&mut backend, "the fixed file is read", |audio| {
        is_at(audio, -6.0) && audio.reflection_settings_issue().is_none()
    });
    backend.exit().unwrap();
}
