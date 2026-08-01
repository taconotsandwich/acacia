use super::*;

#[test]
fn play_apps_register_ui_canvas_descriptor() {
    let app = RuntimePlayBackend::build_app();
    let registry = app.world.get_resource::<NodeComponentRegistry>().unwrap();
    assert!(
        registry.get_by_name("UICanvas").is_some(),
        "play simulation must preserve UICanvas when canonicalizing authoring worlds"
    );
    assert!(app
        .world
        .get_resource::<acacia_ui::UiDocumentAssets>()
        .is_some());

    let render_app = RuntimePlayBackend::build_render_app();
    let registry = render_app
        .world
        .get_resource::<NodeComponentRegistry>()
        .unwrap();
    assert!(
        registry.get_by_name("UICanvas").is_some(),
        "play render snapshots must preserve UICanvas"
    );
    let pipeline = render_app
        .world
        .get_resource::<acacia_render::RenderPipeline>()
        .unwrap();
    assert!(
        pipeline
            .feature_info()
            .iter()
            .any(|feature| feature.id == "acacia::ui_overlay"),
        "play render snapshots must install the UI overlay feature"
    );
}

#[cfg(feature = "editor-package-acacia-storage")]
#[test]
fn enter_configures_global_editor_persistence() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-storage"], "");
    let user_paths = acacia_paths::AcaciaPaths::from_root(project.path().with_extension("user"));
    let expected_save = user_paths
        .editor_play_user_data_dir(project.path())
        .join("saves/slot_0.bin");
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

    let mut data = acacia_storage::PersistenceFields::new();
    data.insert(
        "score".to_string(),
        acacia_storage::PersistenceValue::Integer(9),
    );
    manager.write_save(0, data, Default::default()).unwrap();

    assert!(expected_save.exists());
    assert!(!project.path().join(".acacia/play-user-data").exists());
}

#[cfg(feature = "editor-package-acacia-storage")]
#[test]
fn enter_without_persistence_package_does_not_install_persistence() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-render2d"], "");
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

#[cfg(feature = "editor-package-acacia-storage")]
#[test]
fn enter_uses_player_save_slot_limit() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-storage"], "");
    write_test_setting(
        project.path(),
        "settings/player/persistence.acaciadata",
        "max_save_slots = 2\n",
    );
    let user_paths = acacia_paths::AcaciaPaths::from_root(project.path().with_extension("user"));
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

#[cfg(feature = "editor-package-acacia-storage")]
#[test]
fn enter_rejects_protected_persistence_without_downgrading() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-storage"], "");
    write_test_setting(
        project.path(),
        "settings/player/persistence.acaciadata",
        "encryption = \"aes-256-gcm\"\n",
    );
    let user_paths = acacia_paths::AcaciaPaths::from_root(project.path().with_extension("user"));
    let mut backend = RuntimePlayBackend::new().with_user_paths(user_paths);

    let err = backend
        .enter(&two_root_world(), project.path())
        .unwrap_err();

    assert!(
        err.to_string()
            .contains("does not support protected save data"),
        "protected persistence must fail explicitly instead of silently downgrading: {err}"
    );
}

#[test]
fn scripting_play_app_registers_tween_runtime() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-camera"], "");
    let mut app = RuntimePlayBackend::build_scripting_app();
    RuntimePlayBackend::apply_project_engine_packages(&mut app, project.path()).unwrap();

    assert!(
        app.world
            .get_resource::<acacia_tween::TweenPool>()
            .is_some(),
        "scripted editor play must install the native tween pool used by C# TweenHandle APIs"
    );
    assert!(
        app.world
            .get_resource::<acacia_tween::TweenRegistry>()
            .is_some(),
        "scripted editor play must install the native tween registry used by C# Tween APIs"
    );
    assert!(
        app.world
            .get_resource::<acacia_tween::CompletionTable>()
            .is_some(),
        "scripted editor play must install tween completion storage"
    );
}

#[test]
fn project_2d_engine_packages_register_sprite_runtime() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("acacia.toml"),
        r#"[engine.packages]
enabled = ["acacia-render2d", "acacia-physics2d"]
"#,
    )
    .unwrap();

    let mut app = RuntimePlayBackend::build_scripting_app();
    RuntimePlayBackend::apply_project_engine_packages(&mut app, dir.path()).unwrap();

    let registry = app.world.get_resource::<NodeComponentRegistry>().unwrap();
    assert!(
        registry.get_by_name("SpriteRenderer2D").is_some(),
        "2D editor play must preserve authored SpriteRenderer2D components"
    );
    assert!(
        registry.get_by_name("Tilemap").is_none(),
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
    assert!(registry.get_by_name("SpriteRenderer2D").is_some());
    assert!(registry.get_by_name("Tilemap").is_some());
}

#[test]
fn project_2d_engine_packages_expose_managed_component_probes() {
    const ANIMATOR_2D_KIND: u32 = 36;
    const TRANSFORM_2D_KIND: u32 = 53;
    const AUDIO_SOURCE_2D_KIND: u32 = 54;

    let project = tempfile::tempdir().unwrap();
    write_test_manifest(
        project.path(),
        &["acacia-render2d", "acacia-audio", "acacia-animation3d"],
        "",
    );

    let mut app = RuntimePlayBackend::build_scripting_app();
    RuntimePlayBackend::apply_project_engine_packages(&mut app, project.path()).unwrap();

    let entity = create_node(&mut app.world, acacia_node::NodeDimension::D2);
    app.world.assign_id(entity);
    app.world
        .add_component(entity, acacia_audio::AudioSource2D::default());
    app.world.add_component(
        entity,
        acacia_animation2d::Animator2D::new(Handle::<acacia_animation2d::AnimationClip2D>::new(
            AssetId::new(),
        )),
    );

    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_exists(
            &app.world,
            entity,
            TRANSFORM_2D_KIND
        ),
        Some(true),
        "scripted editor play must expose Transform2D to managed component wrappers"
    );
    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_exists(
            &app.world,
            entity,
            ANIMATOR_2D_KIND
        ),
        Some(true),
        "scripted editor play must expose Animator2D to managed component wrappers"
    );
    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_exists(
            &app.world,
            entity,
            AUDIO_SOURCE_2D_KIND
        ),
        Some(true),
        "scripted editor play must expose AudioSource2D to managed component wrappers"
    );
}

#[test]
fn play_apps_register_video_player() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(
        project.path(),
        &[
            "acacia-video",
            "acacia-ui",
            "acacia-render3d",
            "acacia-audio",
        ],
        "",
    );

    let mut app = RuntimePlayBackend::build_app();
    RuntimePlayBackend::apply_project_engine_packages(&mut app, project.path()).unwrap();
    let registry = app.world.get_resource::<NodeComponentRegistry>().unwrap();
    assert!(
        registry.get_by_name("VideoPlayer").is_some(),
        "video package play must preserve VideoPlayer when canonicalizing worlds"
    );

    let mut scripting_app = RuntimePlayBackend::build_scripting_app();
    RuntimePlayBackend::apply_project_engine_packages(&mut scripting_app, project.path()).unwrap();
    let registry = scripting_app
        .world
        .get_resource::<NodeComponentRegistry>()
        .unwrap();
    assert!(
        registry.get_by_name("VideoPlayer").is_some(),
        "scripted video package play must preserve VideoPlayer when canonicalizing worlds"
    );

    // The render-capable backend also preserves the VideoPlayer descriptor when
    // canonicalizing worlds.
    let render_app = RuntimePlayBackend::build_render_app();
    let registry = render_app
        .world
        .get_resource::<NodeComponentRegistry>()
        .unwrap();
    assert!(registry.get_by_name("VideoPlayer").is_some());
}

#[cfg(feature = "editor-package-acacia-render3d")]
#[test]
fn play_apps_register_render3d_descriptors() {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-render3d"], "");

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
