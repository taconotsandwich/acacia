use super::*;

/// A Play host built without audio refuses a project that enables it, where
/// it would otherwise run the project without its audio.
#[cfg(not(feature = "editor-package-acacia-audio"))]
#[test]
fn play_refuses_a_project_package_this_build_lacks() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-audio"], "");
    let mut app = RuntimePlayBackend::build_scripting_app();
    let error = RuntimePlayBackend::apply_project_engine_packages(&mut app, project.path())
        .expect_err("a project package missing from the build must not reach Play");
    let error = error.to_string();
    assert!(error.contains("`acacia-audio`"), "{error}");
    assert!(error.contains("editor-package-acacia-audio"), "{error}");
}

#[test]
fn play_apps_register_ui_canvas_descriptor() {
    let app = RuntimePlayBackend::build_app();
    let registry = app.world.get_resource::<NodeComponentRegistry>().unwrap();
    assert!(
        registry.get_by_name("UICanvas").is_some(),
        "play simulation must preserve UICanvas when canonicalizing authoring worlds"
    );
    assert!(
        app.world
            .get_resource::<acacia_ui::UiDocumentAssets>()
            .is_some()
    );
}

#[cfg(feature = "editor-package-acacia-persistence")]
#[test]
fn enter_configures_global_editor_persistence() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-persistence"], "");
    let user = tempfile::tempdir().unwrap();
    let user_paths = acacia_paths::AcaciaPaths::from_root(user.path());
    let expected_save = user_paths.data_dir().join("saves/slot_0.bin");
    let editor_play_data = user_paths
        .project_state_dir(project.path())
        .join("editor/play-user-data");
    let mut backend = RuntimePlayBackend::new().with_user_paths(user_paths);
    let world = two_root_world();

    backend.enter(&world, project.path()).unwrap();
    let session = backend.session.as_mut().unwrap();
    let manager = session
        .app
        .world
        .get_resource::<acacia_storage::PersistenceManager>()
        .expect("play mode must install explicit persistence");
    assert_eq!(manager.max_save_slots(), 10);

    let data = acacia_binary::binary_value::encode_table(&acacia_binary::Table::from([(
        "score".to_string(),
        acacia_binary::Value::Integer(9),
    )]))
    .unwrap();
    manager.write_save(0, data, Default::default()).unwrap();

    assert!(expected_save.exists());
    assert!(
        !editor_play_data.exists(),
        "Play must keep its saves with the player's, not in the editor's state"
    );
}

#[cfg(feature = "editor-package-acacia-persistence")]
#[test]
fn play_saves_where_the_player_of_the_same_project_saves() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(
        project.path(),
        &["acacia-persistence"],
        "[project]\nname = \"lantern\"\n",
    );

    let persistence = super::super::project_config::player_persistence(project.path())
        .unwrap()
        .expect("a project with the persistence package keeps save data");

    assert_eq!(
        persistence.root(None).unwrap(),
        acacia_storage::FilesystemBackend::for_app("lantern")
            .unwrap()
            .root(),
        "Play and the built player of a project must share its save data"
    );
}

#[cfg(feature = "editor-package-acacia-persistence")]
#[test]
fn enter_without_persistence_package_does_not_install_persistence() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-rendering2d"], "");
    let mut backend = RuntimePlayBackend::new();

    backend.enter(&two_root_world(), project.path()).unwrap();

    let session = backend.session.as_ref().unwrap();
    assert!(
        session
            .app
            .world
            .get_resource::<acacia_storage::PersistenceManager>()
            .is_none(),
        "play mode must not install persistence unless the project enables the persistence package"
    );
}

#[cfg(feature = "editor-package-acacia-persistence")]
#[test]
fn enter_uses_player_save_slot_limit() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-persistence"], "");
    write_test_setting(
        project.path(),
        "settings/player/persistence.acaciadata",
        "max_save_slots = 2\n",
    );
    let user = tempfile::tempdir().unwrap();
    let user_paths = acacia_paths::AcaciaPaths::from_root(user.path());
    let mut backend = RuntimePlayBackend::new().with_user_paths(user_paths);

    backend.enter(&two_root_world(), project.path()).unwrap();

    let session = backend.session.as_ref().unwrap();
    let manager = session
        .app
        .world
        .get_resource::<acacia_storage::PersistenceManager>()
        .expect("play mode must install explicit persistence");
    assert_eq!(manager.max_save_slots(), 2);
}

#[cfg(feature = "editor-package-acacia-persistence")]
#[test]
fn enter_protects_saves_as_the_player_does() {
    use acacia_binary::binary_value::{decode_table, encode_table};
    use acacia_binary::{Table, Value};
    use acacia_storage::{
        FilesystemBackend, PersistenceEncryption, PersistenceIntegrity, PersistenceManager,
        PersistenceProtection, ProtectedBackend,
    };

    // Cargo sets CARGO_PKG_NAME for every test process, so its value is the
    // secret and the test leaves the environment alone.
    const KEY_ENV: &str = "CARGO_PKG_NAME";
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-persistence"], "");
    write_test_setting(
        project.path(),
        "settings/player/persistence.acaciadata",
        &format!(
            "encryption = \"aes-256-gcm\"\nintegrity = \"hmac-sha256\"\nsecret_key_env = \"{KEY_ENV}\"\n"
        ),
    );
    let user = tempfile::tempdir().unwrap();
    let user_paths = acacia_paths::AcaciaPaths::from_root(user.path());
    let save_root = user_paths.data_dir().to_owned();
    let mut backend = RuntimePlayBackend::new().with_user_paths(user_paths);

    backend
        .enter(&two_root_world(), project.path())
        .expect("Play must accept the save protection the player applies");
    let data = encode_table(&Table::from([("score".to_string(), Value::Integer(9))])).unwrap();
    backend
        .session
        .as_ref()
        .unwrap()
        .app
        .world
        .get_resource::<PersistenceManager>()
        .expect("play mode must install explicit persistence")
        .write_save(0, data, Default::default())
        .unwrap();
    backend.exit().unwrap();

    let protection = PersistenceProtection::from_env(
        PersistenceEncryption::Aes256Gcm,
        PersistenceIntegrity::HmacSha256,
        Some(KEY_ENV),
    )
    .unwrap();
    let protected = PersistenceManager::new(
        ProtectedBackend::new(FilesystemBackend::new(&save_root), protection),
        10,
    );
    let save = protected
        .read_save(0)
        .unwrap()
        .expect("the save Play wrote must open with the player's protection");
    assert_eq!(
        decode_table(&save.data).unwrap().get("score"),
        Some(&Value::Integer(9))
    );
    assert!(
        PersistenceManager::filesystem(&save_root, 10)
            .read_save(0)
            .is_err(),
        "Play must not write the save unprotected"
    );
}

#[test]
fn scripting_play_app_registers_tween_runtime() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-tweening"], "");
    let mut app = RuntimePlayBackend::build_scripting_app();
    RuntimePlayBackend::apply_project_engine_packages(&mut app, project.path()).unwrap();

    assert!(
        app.world
            .get_resource::<acacia_tween::runtime::TweenRuntime>()
            .is_some(),
        "scripted editor play must install the native timeline used by C# TweenHandle APIs"
    );
    assert!(
        app.world
            .get_resource::<acacia_tween::TweenRegistry>()
            .is_some(),
        "scripted editor play must install the native tween registry used by C# Tween APIs"
    );
    assert!(
        app.world
            .get_resource::<acacia_tween::CompletionQueueFfi>()
            .is_some(),
        "scripted editor play must install tween completion storage"
    );
}

#[cfg(feature = "editor-package-acacia-persistence")]
#[test]
fn enter_rejects_invalid_persistence_fields_and_scope() {
    for (path, contents, expected) in [
        (
            "settings/player/persistence.acaciadata",
            "max_save_slots = 2\nunexpected = true\n",
            "unknown field",
        ),
        (
            "settings/project/persistence.acaciadata",
            "max_save_slots = 2\n",
            "no registered settings provider owns that key",
        ),
    ] {
        let project = tempfile::tempdir().unwrap();
        write_test_manifest(project.path(), &["acacia-persistence"], "");
        write_test_setting(project.path(), path, contents);
        let user_paths =
            acacia_paths::AcaciaPaths::from_root(project.path().with_extension("user"));
        let mut backend = RuntimePlayBackend::new().with_user_paths(user_paths);
        let error = backend
            .enter(&two_root_world(), project.path())
            .unwrap_err();
        assert!(error.to_string().contains(expected), "{path}: {error}");
    }
}

#[test]
fn project_2d_engine_packages_register_sprite_runtime() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("acacia.toml"),
        r#"[engine.packages]
enabled = ["acacia-rendering2d", "acacia-physics2d"]
"#,
    )
    .unwrap();

    let mut app = RuntimePlayBackend::build_scripting_app();
    RuntimePlayBackend::apply_project_engine_packages(&mut app, dir.path()).unwrap();

    let registry = app.world.get_resource::<NodeComponentRegistry>().unwrap();
    assert!(
        registry.get_by_name("SpriteRenderer").is_some(),
        "2D editor play must preserve authored SpriteRenderer components"
    );
    assert!(
        registry.get_by_name("Animator2D").is_none(),
        "2D editor play must not install animator components without the animation package"
    );
    assert!(
        registry.get_by_name("Tilemap2D").is_none(),
        "2D editor play must not install tilemap components without the tilemap package"
    );
    assert!(
        app.world
            .get_resource::<acacia_render2d::SortLayers>()
            .is_some(),
        "2D editor play must install sprite runtime resources"
    );
}

#[cfg(feature = "editor-package-acacia-tilemap")]
#[test]
fn project_tilemap_package_registers_tilemap_runtime() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("acacia.toml"),
        r#"[engine.packages]
enabled = ["acacia-tilemap"]
"#,
    )
    .unwrap();

    let mut app = RuntimePlayBackend::build_scripting_app();
    RuntimePlayBackend::apply_project_engine_packages(&mut app, dir.path()).unwrap();

    let registry = app.world.get_resource::<NodeComponentRegistry>().unwrap();
    assert!(registry.get_by_name("SpriteRenderer").is_some());
    assert!(registry.get_by_name("Tilemap2D").is_some());
}

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[test]
fn play_apps_register_render3d_descriptors() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-rendering3d"], "");

    let mut app = RuntimePlayBackend::build_app();
    RuntimePlayBackend::apply_project_engine_packages(&mut app, project.path()).unwrap();
    let registry = app.world.get_resource::<NodeComponentRegistry>().unwrap();
    assert!(
        registry.get_by_name("Camera3D").is_some(),
        "3D package play must preserve Camera3D when canonicalizing worlds"
    );
    assert!(
        registry.get_by_name("DirectionalLight3D").is_some(),
        "3D package play must preserve DirectionalLight3D when canonicalizing worlds"
    );

    let mut scripting_app = RuntimePlayBackend::build_scripting_app();
    RuntimePlayBackend::apply_project_engine_packages(&mut scripting_app, project.path()).unwrap();
    let registry = scripting_app
        .world
        .get_resource::<NodeComponentRegistry>()
        .unwrap();
    assert!(
        registry.get_by_name("Camera3D").is_some(),
        "scripted 3D package play must preserve Camera3D when canonicalizing worlds"
    );
    assert!(
        registry.get_by_name("DirectionalLight3D").is_some(),
        "scripted 3D package play must preserve DirectionalLight3D when canonicalizing worlds"
    );
}
