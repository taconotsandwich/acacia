use std::path::Path;

use acacia_paths::AcaciaPaths;

use super::*;

fn write_test_manifest(project: &Path, packages: &[&str], extra: &str) {
    let packages = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        project.join("test-project.acaprj"),
        format!("[engine.packages]\nenabled = [{packages}]\n{extra}"),
    )
    .unwrap();
}

fn write_test_setting(project: &Path, relative: &str, content: &str) {
    let path = project.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

/// Run the play setup for `project`, as Play does on entry.
fn set_up(project: &Path, user_paths: Option<&AcaciaPaths>) -> Result<App, PlayError> {
    let mut app = App::new();
    configure(
        &mut app,
        &PlaySetup {
            project_root: project,
            user_paths,
        },
    )?;
    Ok(app)
}

#[test]
fn play_setup_configures_global_editor_persistence() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-persistence"], "");
    let user = tempfile::tempdir().unwrap();
    let user_paths = AcaciaPaths::from_root(user.path());
    let expected_save = user_paths.data_dir().join("saves/slot_0.bin");
    let editor_play_data = user_paths
        .project_state_dir(project.path())
        .join("editor/play-user-data");

    let app = set_up(project.path(), Some(&user_paths)).unwrap();
    let saves = app
        .world
        .get_resource::<acacia_storage::SaveSystem>()
        .expect("play mode must install explicit persistence");
    assert_eq!(saves.max_save_slots(), 10);

    let data = acacia_binary::binary_value::encode_table(&acacia_binary::Table::from([(
        "score".to_string(),
        acacia_binary::Value::Integer(9),
    )]))
    .unwrap();
    saves
        .write_raw(
            "slot_0",
            acacia_storage::SavePayload {
                data,
                ..Default::default()
            },
        )
        .unwrap();

    assert!(expected_save.exists());
    assert!(
        !editor_play_data.exists(),
        "Play must keep its saves with the player's, not in the editor's state"
    );
}

#[test]
fn play_saves_where_the_player_of_the_same_project_saves() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("lantern.acaprj"),
        "[project]\n[engine.packages]\nenabled = [\"acacia-persistence\"]\n",
    )
    .unwrap();

    let persistence = player_persistence(project.path())
        .unwrap()
        .expect("a project with the persistence package keeps save data");

    assert_eq!(
        persistence.root(None).unwrap(),
        acacia_storage::FilesystemBackend::for_app("lantern").unwrap().root(),
        "Play and the built player of a project must share its save data"
    );
}

#[test]
fn play_and_packed_player_saves_survive_project_rename_and_manual_rename() {
    use acacia_binary::binary_value::{decode_table, encode_table};
    use acacia_binary::{Table, Value};
    use acacia_storage::{FilesystemBackend, SavePayload, SaveSystem, browser_storage_prefix};

    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("folder-independent");
    std::fs::create_dir(&project_dir).unwrap();
    // Start with a project that has NO save_name line.
    std::fs::write(
        project_dir.join("original-game.acaprj"),
        "[project]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = [\"acacia-persistence\"]\n",
    )
    .unwrap();

    let before = player_persistence(&project_dir).unwrap().unwrap();
    let before_root = before.root(None).unwrap();
    assert_eq!(before_root, FilesystemBackend::for_app("original-game").unwrap().root());

    // Isolate the actual save write inside a temporary root using the resolved app directory name
    // so the test never pollutes the user's real data directory.
    let sandbox = tempfile::tempdir().unwrap();
    let save_dir_for = |persistence: &acacia_runtime::PlayerPersistence| {
        let leaf = persistence.root(None).unwrap();
        let name = leaf.file_name().unwrap();
        sandbox.path().join(name)
    };

    // Write a save before rename through Play's resolved save key.
    let save_dir_before = save_dir_for(&before);
    let data = encode_table(&Table::from([("level".to_string(), Value::Integer(7))])).unwrap();
    SaveSystem::filesystem(&save_dir_before, 10)
        .write_raw(
            "slot_0",
            SavePayload {
                data,
                ..Default::default()
            },
        )
        .unwrap();

    // 1. Rename via rename_project: writes save_name = "original-game" so saves survive.
    let renamed = acacia_project::manifest::rename_project(&project_dir, "renamed-game").unwrap();
    assert_eq!(renamed.save_name, "original-game");
    assert!(renamed.save_name_written);

    let after_play = player_persistence(&project_dir).unwrap().unwrap();
    assert_eq!(after_play.root(None).unwrap(), before_root);
    let loaded_play = SaveSystem::filesystem(save_dir_for(&after_play), 10)
        .read_raw("slot_0")
        .unwrap()
        .expect("Play must still see the save after rename");
    assert_eq!(
        decode_table(&loaded_play.data).unwrap().get("level"),
        Some(&Value::Integer(7))
    );

    // Packed player uses RuntimeManifest.save_name, which also points to the same save root and browser prefix.
    let packed_manifest = ProjectManifest::load(&project_dir).unwrap();
    assert_eq!(packed_manifest.project.name, "renamed-game");
    assert_eq!(packed_manifest.project.effective_save_name(), "original-game");
    let packed_persistence = acacia_runtime::PlayerPersistence::new(
        packed_manifest.project.effective_save_name().to_owned(),
        10,
        "none".to_string(),
        "none".to_string(),
        None,
    );
    assert_eq!(packed_persistence.root(None).unwrap(), before_root);
    assert_eq!(
        browser_storage_prefix(packed_manifest.project.effective_save_name()),
        "acacia:original-game:"
    );

    // 2. Rename the .acaprj file by hand with save_name present: saves still survive.
    std::fs::rename(
        project_dir.join("renamed-game.acaprj"),
        project_dir.join("hand-renamed.acaprj"),
    )
    .unwrap();
    let after_manual = player_persistence(&project_dir).unwrap().unwrap();
    assert_eq!(after_manual.root(None).unwrap(), before_root);
    let loaded_manual = SaveSystem::filesystem(save_dir_for(&after_manual), 10)
        .read_raw("slot_0")
        .unwrap()
        .expect("manual rename with save_name present must keep saves");
    assert_eq!(
        decode_table(&loaded_manual.data).unwrap().get("level"),
        Some(&Value::Integer(7))
    );

    // 3. A second project with a different save_name does NOT see the first project's saves.
    let other_dir = temp.path().join("other-project");
    std::fs::create_dir(&other_dir).unwrap();
    std::fs::write(
        other_dir.join("hand-renamed.acaprj"),
        "[project]\nsave_name = \"other-game\"\n\n[engine.packages]\nenabled = [\"acacia-persistence\"]\n",
    )
    .unwrap();
    let other = player_persistence(&other_dir).unwrap().unwrap();
    assert_ne!(other.root(None).unwrap(), before_root);
    assert_eq!(browser_storage_prefix("other-game"), "acacia:other-game:");
    assert!(
        SaveSystem::filesystem(save_dir_for(&other), 10)
            .read_raw("slot_0")
            .unwrap()
            .is_none(),
        "different save_names must not see each other's saves"
    );
}

#[test]
fn play_setup_without_persistence_package_does_not_install_persistence() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-rendering2d"], "");

    let app = set_up(project.path(), None).unwrap();

    assert!(
        app.world.get_resource::<acacia_storage::SaveSystem>().is_none(),
        "play mode must not install persistence unless the project enables the persistence package"
    );
}

#[test]
fn play_setup_uses_player_save_slot_limit() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-persistence"], "");
    write_test_setting(
        project.path(),
        "settings/player/persistence.acaciadata",
        "max_save_slots = 2\n",
    );
    let user = tempfile::tempdir().unwrap();
    let user_paths = AcaciaPaths::from_root(user.path());

    let app = set_up(project.path(), Some(&user_paths)).unwrap();

    let saves = app
        .world
        .get_resource::<acacia_storage::SaveSystem>()
        .expect("play mode must install explicit persistence");
    assert_eq!(saves.max_save_slots(), 2);
}

#[test]
fn play_setup_protects_saves_as_the_player_does() {
    use acacia_binary::binary_value::{decode_table, encode_table};
    use acacia_binary::{Table, Value};
    use acacia_storage::{
        FilesystemBackend, PersistenceEncryption, PersistenceIntegrity, PersistenceProtection, ProtectedBackend,
        SaveSystem,
    };

    // Cargo sets CARGO_PKG_NAME for every test process, so its value is the
    // secret and the test leaves the environment alone.
    const KEY_ENV: &str = "CARGO_PKG_NAME";
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-persistence"], "");
    write_test_setting(
        project.path(),
        "settings/player/persistence.acaciadata",
        &format!("encryption = \"aes-256-gcm\"\nintegrity = \"hmac-sha256\"\nsecret_key_env = \"{KEY_ENV}\"\n"),
    );
    let user = tempfile::tempdir().unwrap();
    let user_paths = AcaciaPaths::from_root(user.path());
    let save_root = user_paths.data_dir().to_owned();

    let app =
        set_up(project.path(), Some(&user_paths)).expect("Play must accept the save protection the player applies");
    let data = encode_table(&Table::from([("score".to_string(), Value::Integer(9))])).unwrap();
    app.world
        .get_resource::<SaveSystem>()
        .expect("play mode must install explicit persistence")
        .write_raw(
            "slot_0",
            acacia_storage::SavePayload {
                data,
                ..Default::default()
            },
        )
        .unwrap();

    let protection = PersistenceProtection::from_env(
        PersistenceEncryption::Aes256Gcm,
        PersistenceIntegrity::HmacSha256,
        Some(KEY_ENV),
    )
    .unwrap();
    let protected = SaveSystem::new(
        ProtectedBackend::new(FilesystemBackend::new(&save_root), protection),
        10,
    );
    let save = protected
        .read_raw("slot_0")
        .unwrap()
        .expect("the save Play wrote must open with the player's protection");
    assert_eq!(decode_table(&save.data).unwrap().get("score"), Some(&Value::Integer(9)));
    assert!(
        SaveSystem::filesystem(&save_root, 10).read_raw("slot_0").is_err(),
        "Play must not write the save unprotected"
    );
}
