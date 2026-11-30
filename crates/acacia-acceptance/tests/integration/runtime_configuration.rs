use acacia_core::AssetId;
use acacia_editor_play::PlayModeBackend;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_editor_runtime::test_support::{two_root_world, write_test_manifest};
use acacia_node::{NodeComponentRegistry, create_node};

#[test]
fn play_apps_of_a_ui_project_register_ui_canvas_descriptor() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-ui"], "");
    let mut app = RuntimePlayBackend::build_app();
    RuntimePlayBackend::apply_project_engine_packages(&mut app, project.path(), &[]).unwrap();
    let registry = app.world.get_resource::<NodeComponentRegistry>().unwrap();
    assert!(
        registry.get_by_name("UICanvas").is_some(),
        "play simulation must preserve UICanvas when canonicalizing authoring worlds"
    );
    assert!(
        app.world
            .get_resource::<acacia_ui_mount::UiDocumentAssets>()
            .is_some()
    );
}

#[test]
fn enter_without_persistence_package_does_not_install_persistence() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-rendering2d"], "");
    let mut backend = RuntimePlayBackend::new(&["acacia-rendering2d"]);

    backend.enter(&two_root_world(), project.path()).unwrap();

    let world = backend.play_session().unwrap().world();
    assert!(
        world
            .get_resource::<acacia_storage::PersistenceManager>()
            .is_none(),
        "play mode must not install persistence unless the project enables the persistence package"
    );
}

#[test]
fn project_2d_engine_packages_register_sprite_runtime() {
    crate::initialize_editor_registry();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("acacia.toml"),
        r#"[engine.packages]
enabled = ["acacia-rendering2d", "acacia-physics2d"]
"#,
    )
    .unwrap();

    let mut app = RuntimePlayBackend::build_scripting_app();
    RuntimePlayBackend::apply_project_engine_packages(
        &mut app,
        dir.path(),
        &["acacia-rendering2d", "acacia-physics2d"],
    )
    .unwrap();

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

#[test]
fn project_tilemap_package_registers_tilemap_runtime() {
    crate::initialize_editor_registry();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("acacia.toml"),
        r#"[engine.packages]
enabled = ["acacia-tilemap"]
"#,
    )
    .unwrap();

    let mut app = RuntimePlayBackend::build_scripting_app();
    RuntimePlayBackend::apply_project_engine_packages(
        &mut app,
        dir.path(),
        &["acacia-tilemap", "acacia-rendering2d"],
    )
    .unwrap();

    let registry = app.world.get_resource::<NodeComponentRegistry>().unwrap();
    assert!(registry.get_by_name("SpriteRenderer").is_some());
    assert!(registry.get_by_name("Tilemap2D").is_some());
}

#[test]
fn project_2d_engine_packages_expose_managed_component_probes() {
    crate::initialize_editor_registry();
    const ANIMATOR_2D_KIND: u32 = 36;
    const TRANSFORM_2D_KIND: u32 = 53;
    const AUDIO_SOURCE_2D_KIND: u32 = 54;

    let project = tempfile::tempdir().unwrap();
    write_test_manifest(
        project.path(),
        &["acacia-animation2d", "acacia-audio", "acacia-animation3d"],
        "",
    );

    let mut app = RuntimePlayBackend::build_scripting_app();
    RuntimePlayBackend::apply_project_engine_packages(
        &mut app,
        project.path(),
        &[
            "acacia-animation2d",
            "acacia-rendering2d",
            "acacia-audio",
            "acacia-animation3d",
        ],
    )
    .unwrap();

    let entity = create_node(&mut app.world, acacia_node::NodeDimension::D2);
    app.world.assign_id(entity);
    app.world
        .add_component(entity, acacia_audio::AudioSource2D::default());
    app.world.add_component(
        entity,
        acacia_animation2d::Animator2D::new(acacia_loader::Handle::<
            acacia_animation2d::SpriteAnimationClip,
        >::new(AssetId::new())),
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
fn play_apps_register_render3d_descriptors() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &["acacia-rendering3d"], "");

    let mut app = RuntimePlayBackend::build_app();
    RuntimePlayBackend::apply_project_engine_packages(
        &mut app,
        project.path(),
        &["acacia-rendering3d", "acacia-post"],
    )
    .unwrap();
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
    RuntimePlayBackend::apply_project_engine_packages(
        &mut scripting_app,
        project.path(),
        &["acacia-rendering3d", "acacia-post"],
    )
    .unwrap();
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
