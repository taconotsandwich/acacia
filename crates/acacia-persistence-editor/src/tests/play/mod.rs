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
        project.join("acacia.toml"),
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
    write_test_manifest(
        project.path(),
        &["acacia-persistence"],
        "[project]\nname = \"lantern\"\n",
    );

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
