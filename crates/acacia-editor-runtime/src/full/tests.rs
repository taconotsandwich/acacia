use super::*;
#[cfg(feature = "editor-package-acacia-render")]
use acacia_core::AssetId;
use acacia_ecs::LocalTransform3D;
#[cfg(feature = "editor-package-acacia-input")]
use acacia_input::InputResource;
use acacia_loader::Handle;
#[cfg(feature = "editor-package-acacia-render")]
use acacia_material::MaterialStore;
use acacia_node::create_node;
use acacia_physics3d::{Collider3D, Rigidbody3D};
#[cfg(feature = "editor-package-acacia-render")]
use acacia_render::components::{MaterialId, MeshFilter, MeshRenderer};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};
use uuid::Uuid;

#[test]
fn scripting_app_installs_recurring_pending_script_attach_pass() {
    let source = include_str!("app_stack.rs");
    assert!(source.contains("acacia_runtime::install_pending_managed_script_attach_pass(&mut app)"));
}

/// Build a valid one-node world with a dynamic body dropped from `start_y`,
/// by spawning into a temp world and serializing it. Going through
/// `save_world_node` guarantees the `NodeFile` uses the exact on-disk schema
/// (component descriptor keys + payload wrapping) rather than hand-authored
/// TOML.
fn falling_body_world(start_y: f32) -> NodeFile {
    let mut app = RuntimePlayBackend::build_app();
    let entity = create_node(&mut app.world, acacia_node::NodeDimension::D3);
    app.world.assign_id(entity);
    app.world.add_component(entity, Rigidbody3D::default());
    app.world.add_component(entity, Collider3D::sphere(0.5));
    if let Some(transform) = app.world.get_component_mut::<LocalTransform3D>(entity) {
        transform.position.y = start_y;
    }
    save_world_node(&app.world, Uuid::new_v4(), "FallingWorld", &[entity])
        .expect("world should serialize")
}

fn two_root_world() -> NodeFile {
    let mut app = RuntimePlayBackend::build_app();
    let root_a = create_node(&mut app.world, acacia_node::NodeDimension::D3);
    app.world.assign_id(root_a);
    let root_b = create_node(&mut app.world, acacia_node::NodeDimension::D3);
    app.world.assign_id(root_b);
    save_world_node(
        &app.world,
        Uuid::new_v4(),
        "TwoRootWorld",
        &[root_a, root_b],
    )
    .expect("world should serialize")
}

fn authored_script_world() -> NodeFile {
    use acacia_node::{NodeData, NodeDimension, NodeHeader, NodeSettings, Transform3DData};

    let mut scripts = toml::Table::new();
    scripts.insert(
        "SomeScript".to_string(),
        toml::Value::Table(toml::Table::new()),
    );
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "ScriptedWorld".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: "Scripted".to_string(),
            order: 0,
            parent: None,
            dimension: Some(NodeDimension::D3.as_serialized_key().to_string()),
            transform_3d: Some(Transform3DData::default()),
            transform_2d: None,
            components: toml::Table::new(),
            scripts,
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    }
}

fn ui_canvas_world(document: AssetId) -> NodeFile {
    let mut app = RuntimePlayBackend::build_app();
    let entity = create_node(&mut app.world, acacia_node::NodeDimension::General);
    app.world.assign_id(entity);
    app.world.add_component(
        entity,
        acacia_ui::UICanvas {
            document: acacia_loader::Handle::<acacia_ui::UIDocument>::new(document),
            mode: acacia_ui::RenderMode::ScreenSpaceOverlay,
            scale_mode: acacia_ui::CanvasScaleMode::ConstantPixelSize,
            target_window: acacia_window::PRIMARY_WINDOW_ID,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [1280.0, 720.0],
            screen_match_mode: acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
        },
    );
    save_world_node(&app.world, Uuid::new_v4(), "UiWorld", &[entity])
        .expect("world should serialize")
}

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

fn body_y(world: &NodeFile) -> f32 {
    world.nodes[0].transform_3d.as_ref().unwrap().position[1]
}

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
        .join("saves/slot_0.toml");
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

    let mut data = toml::value::Table::new();
    data.insert("score".to_string(), toml::Value::Integer(9));
    manager.write_save(0, 1, data, Default::default()).unwrap();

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
        registry.get_by_name("Tilemap").is_some(),
        "2D editor play must preserve authored Tilemap components"
    );
    assert!(
        app.world
            .get_resource::<acacia_render2d::SortLayers>()
            .is_some(),
        "2D editor play must install sprite runtime resources"
    );
}

#[test]
fn project_2d_engine_packages_expose_managed_component_probes() {
    const ANIMATOR_2D_KIND: u32 = 36;
    const TRANSFORM_2D_KIND: u32 = 53;
    const AUDIO_SOURCE_2D_KIND: u32 = 54;

    let project = tempfile::tempdir().unwrap();
    write_test_manifest(
        project.path(),
        &["acacia-render2d", "acacia-audio", "acacia-animation"],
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
        acacia_render2d::Animator2D::new(Handle::<acacia_render2d::AnimationClip2D>::new(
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
fn play_apps_register_video_player_and_render_app_splices_cutscene() {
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

    // The render-capable backend renders the cutscene: the feature must be
    // present and ordered before the UI overlay so UI draws on top.
    let render_app = RuntimePlayBackend::build_render_app();
    let registry = render_app
        .world
        .get_resource::<NodeComponentRegistry>()
        .unwrap();
    assert!(registry.get_by_name("VideoPlayer").is_some());
    let pipeline = render_app
        .world
        .get_resource::<acacia_render::RenderPipeline>()
        .unwrap();
    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
    let cutscene = ids.iter().position(|id| *id == "acacia::video_cutscene");
    let ui = ids.iter().position(|id| *id == "acacia::ui_overlay");
    assert!(
        cutscene.is_some(),
        "render play must install the video cutscene feature, got {ids:?}"
    );
    assert!(
        cutscene < ui,
        "the cutscene must draw under the UI overlay, got {ids:?}"
    );
}

#[test]
fn enter_loads_world_and_reports_logs() {
    let world = falling_body_world(10.0);
    let mut backend = RuntimePlayBackend::new();

    let result = backend.enter(&world, Path::new(".")).unwrap();
    assert!(backend.is_active());
    assert_eq!(result.frame, 0);
    assert!(result.logs.iter().any(|log| log.message.contains("loaded")));

    // The freshly loaded world reads back at the authored height.
    let readback = backend.snapshot().unwrap();
    assert!((body_y(&readback) - 10.0).abs() < 1e-4);
}

#[test]
fn enter_hydrates_ui_documents_for_live_play_snapshots() {
    let project = tempfile::tempdir().unwrap();
    let asset_id = AssetId::new();
    let ui_dir = project.path().join("assets/ui");
    std::fs::create_dir_all(&ui_dir).unwrap();
    std::fs::write(
        ui_dir.join("hud.html"),
        "<!doctype html><html><body><div id=\"probe\">Ready</div></body></html>",
    )
    .unwrap();
    std::fs::write(
        project.path().join("assets.registry"),
        format!(
            "[[assets]]\nid = \"{}\"\npath = \"ui/hud.html\"\nkey = \"project://assets/ui/hud.html\"\ntype_name = \"UIDocument\"\n",
            asset_id
        ),
    )
    .unwrap();

    let world = ui_canvas_world(asset_id);
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&world, project.path()).unwrap();
    backend.step(1).unwrap();

    let snapshots = backend.ui_canvas_snapshots().unwrap();
    assert_eq!(snapshots.len(), 1);
    assert!(snapshots[0].document.dom.query_selector("#probe").is_some());
}

#[test]
fn enter_loads_multi_root_world() {
    let world = two_root_world();
    let mut backend = RuntimePlayBackend::new();

    let result = backend.enter(&world, Path::new(".")).unwrap();

    assert_eq!(result.frame, 0);
    assert!(result
        .logs
        .iter()
        .any(|log| log.message.contains("loaded 2 entities")));
    let readback = backend.snapshot().unwrap();
    assert_eq!(
        readback
            .nodes
            .iter()
            .filter(|node| node.parent.is_none())
            .count(),
        2
    );
}

#[test]
fn enter_hydrates_authored_layer_settings_at_play_start() {
    use acacia_ecs::tags::{CollisionMatrices, LayerNames};

    // Author a project with custom layer names and a 3D collision matrix that
    // disables the (0,1) layer pair, exactly as the editor would write it.
    let project = tempfile::tempdir().unwrap();
    let settings_dir = project.path().join("settings/project");
    std::fs::create_dir_all(&settings_dir).unwrap();
    let mut rows_3d = [u32::MAX; 32];
    rows_3d[0] = u32::MAX & !(1 << 1);
    rows_3d[1] = u32::MAX & !(1 << 0);
    let contents = format!(
        "layer_names = \"Default,Gameplay,,UI\"\ncollision_matrix_3d = [{}]\n",
        rows_3d
            .iter()
            .map(|m| m.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
    std::fs::write(settings_dir.join("layers.acaciadata"), contents).unwrap();

    let world = falling_body_world(10.0);
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&world, project.path()).unwrap();

    // The play world picked up the authored settings at play start: layer
    // names resolve and the collision matrix bridge carries the disabled pair.
    let world = &backend.session.as_ref().unwrap().app.world;
    let names = world.resource::<LayerNames>();
    assert_eq!(names.get(1), Some("Gameplay"));
    assert_eq!(names.get(3), Some("UI"));
    let matrices = world.resource::<CollisionMatrices>();
    assert_eq!(matrices.matrix_3d[0] & (1 << 1), 0, "(0,1) disabled in 3D");
    assert_eq!(matrices.matrix_3d[1] & (1 << 0), 0, "(1,0) disabled in 3D");
    // An absent 2D matrix stays at the all-collide default.
    assert_eq!(matrices.matrix_2d, [u32::MAX; 32]);
}

#[cfg(feature = "editor-package-acacia-input")]
#[test]
fn scripting_play_app_loads_authored_input_settings() {
    let project = tempfile::tempdir().unwrap();
    let settings_dir = project.path().join("settings/project");
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
        settings_dir.join("input.acaciadata"),
        r#"
type = "InputSettings"
default_scheme = "KeyboardMouse"
log_capacity = 120

[input.schemes.KeyboardMouse]
devices = ["Keyboard", "Mouse"]

[input.maps.Player.actions.Move]
type = "Vector2"

[[input.maps.Player.actions.Move.bindings]]
scheme = "KeyboardMouse"
composite = "ArrowKeys"

[input.maps.Player.actions.Click]
type = "Button"

[[input.maps.Player.actions.Click.bindings]]
scheme = "KeyboardMouse"
path = "Mouse/LeftButton"
"#,
    )
    .unwrap();

    let mut app = RuntimePlayBackend::build_scripting_app();
    load_all_settings(&mut app.world, project.path());

    let input = app.world.resource::<InputResource>();
    assert_eq!(
        input.action_maps.active_scheme.as_deref(),
        Some("KeyboardMouse")
    );
    let player = input
        .action_maps
        .maps
        .get("Player")
        .expect("Player action map loaded");
    assert!(
        player.actions.contains_key("Move"),
        "Player/Move action loaded"
    );
    assert!(
        player.actions.contains_key("Click"),
        "Player/Click action loaded"
    );
}

#[test]
fn enter_without_settings_dir_keeps_default_layers() {
    use acacia_ecs::tags::LayerNames;

    // No settings/project/ at all: play still starts and the world keeps the
    // default layer names (the hydration call is a no-op for a missing dir).
    let project = tempfile::tempdir().unwrap();
    let world = falling_body_world(10.0);
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&world, project.path()).unwrap();

    let world = &backend.session.as_ref().unwrap().app.world;
    let names = world.resource::<LayerNames>();
    assert_eq!(names.get(0), Some("Default"));
    assert_eq!(names.get(1), None);
}

#[test]
fn send_command_without_session_errors() {
    let mut backend = RuntimePlayBackend::new();
    let err = backend
        .send_command("ChessGame", "Command", "e2e4")
        .unwrap_err();
    assert!(matches!(err, PlayError::NotActive));
}

#[test]
fn send_input_without_session_errors() {
    let mut backend = RuntimePlayBackend::new();
    let err = backend.send_input(&["ArrowRight".to_string()]).unwrap_err();
    assert!(matches!(err, PlayError::NotActive));
}

#[test]
fn stepping_advances_simulation_observably() {
    let world = falling_body_world(10.0);
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&world, Path::new(".")).unwrap();

    let stepped = backend.step(60).unwrap();
    assert_eq!(stepped.frame, 60);

    let after = backend.snapshot().unwrap();
    assert!(
        body_y(&after) < 10.0,
        "body should have fallen under gravity after 60 steps, y = {}",
        body_y(&after)
    );
}

#[test]
fn play_is_deterministic_across_runs() {
    let run = || {
        let world = falling_body_world(10.0);
        let mut backend = RuntimePlayBackend::new();
        backend.enter(&world, Path::new(".")).unwrap();
        backend.step(120).unwrap();
        body_y(&backend.snapshot().unwrap())
    };

    let first = run();
    let second = run();
    assert!(
        (first - second).abs() < 1e-6,
        "identical world + steps must yield identical state: {first} vs {second}"
    );
    // Sanity: the deterministic value is an actual fall, not the start.
    assert!(first < 10.0);
}

#[test]
fn editor_play_stack_steps_physics_once_per_fixed_tick() {
    // The editor builds its physics-only play app through two paths that both
    // add the physics plugin: `build_app` (the base physics stack) and, when the
    // project manifest selects a physics package, `apply_project_engine_packages`
    // (see `backend.rs::enter`). `App::add_plugin` does not deduplicate, so
    // before the plugin idempotency guard this registered every physics system
    // twice and stepped the simulation twice per FixedUpdate tick. Assert the
    // stacked path produces the same trajectory as a single registration.
    let world = falling_body_world(10.0);

    // Reference: a project whose manifest selects no physics package, so only
    // `build_app`'s base stack registers physics -- exactly one step per tick.
    let reference_y = {
        let project = tempfile::tempdir().unwrap();
        let mut backend = RuntimePlayBackend::new();
        backend.enter(&world, project.path()).unwrap();
        backend.step(30).unwrap();
        body_y(&backend.snapshot().unwrap())
    };

    // Subject: a project that selects the 3D physics package, exercising the
    // `build_app` + `apply_project_engine_packages` double path. With the guard
    // in place the second `Physics3DPlugin::build` is a no-op, so the body must
    // follow the identical single-step trajectory.
    let subject_y = {
        let project = tempfile::tempdir().unwrap();
        write_test_manifest(project.path(), &["acacia-physics3d"], "");
        let mut backend = RuntimePlayBackend::new();
        backend.enter(&world, project.path()).unwrap();
        backend.step(30).unwrap();
        body_y(&backend.snapshot().unwrap())
    };

    assert!(
        (subject_y - reference_y).abs() < 1e-6,
        "editor play stack must step physics exactly once per FixedUpdate tick; \
         selecting the physics package altered the trajectory \
         (subject y = {subject_y}, single-registration reference y = {reference_y}) -- \
         physics is being registered twice"
    );
    // Sanity: the body actually fell, so the equality above is meaningful.
    assert!(
        subject_y < 10.0,
        "body should fall under gravity, y was {subject_y}"
    );
}

#[test]
fn panic_in_scripted_step_runs_cleanup_and_shutdown() {
    use acacia_ecs::system::param::ResMut;
    use acacia_ecs::{Phase, Resource};

    struct PanicMarker;
    impl Resource for PanicMarker {}
    struct CleanupProbe {
        calls: Arc<AtomicUsize>,
        fail: Arc<AtomicBool>,
    }
    impl Resource for CleanupProbe {}

    fn boom_system(_m: ResMut<PanicMarker>) {
        panic!("script went boom");
    }

    fn managed_cleanup(world: &mut acacia_ecs::World) -> Result<(), String> {
        let probe = world.resource::<CleanupProbe>();
        probe.calls.fetch_add(1, Ordering::SeqCst);
        if probe.fail.load(Ordering::SeqCst) {
            Err("injected panic cleanup failure".to_string())
        } else {
            Ok(())
        }
    }

    let world = falling_body_world(10.0);
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&world, Path::new(".")).unwrap();
    assert!(backend.is_active());

    let cleanup_calls = Arc::new(AtomicUsize::new(0));
    let cleanup_fails = Arc::new(AtomicBool::new(true));
    let shutdown_calls = Arc::new(AtomicUsize::new(0));

    // Inject a panicking system into the live session's app, then step. The
    // Layer-1 guard must catch it rather than abort the test process.
    {
        let session = backend
            .session
            .as_mut()
            .expect("session active after enter");
        session.app.add_resource(PanicMarker);
        session.app.add_resource(CleanupProbe {
            calls: cleanup_calls.clone(),
            fail: cleanup_fails.clone(),
        });
        session.app.add_system(Phase::Update, boom_system);
        session.app.set_managed_cleanup_for_tests(managed_cleanup);
        session.scripting = Some(ScriptingState { last_log_id: 0 });
        let shutdown_calls = shutdown_calls.clone();
        session
            .app
            .add_shutdown_hook("panic-cleanup-test-counter", move |_| {
                shutdown_calls.fetch_add(1, Ordering::SeqCst);
                Ok(())
            });
    }

    let err = backend
        .step(1)
        .expect_err("a panicking tick must yield Err, not abort");
    assert!(
        matches!(err, PlayError::Backend(_)),
        "expected a Backend error carrying the panic, got {err:?}"
    );

    assert!(backend.is_active());
    assert!(backend.scripts_loaded());
    assert!(backend.session.is_none());
    assert!(backend.cleanup_pending.is_some());
    assert_eq!(cleanup_calls.load(Ordering::SeqCst), 1);
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 0);
    assert!(matches!(backend.step(1), Err(PlayError::Backend(_))));
    assert_eq!(cleanup_calls.load(Ordering::SeqCst), 1);

    cleanup_fails.store(false, Ordering::SeqCst);
    backend
        .exit()
        .expect("exit should retry poisoned-session cleanup");
    assert!(!backend.is_active());
    assert_eq!(cleanup_calls.load(Ordering::SeqCst), 2);
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);

    backend
        .exit()
        .expect("finished panic cleanup is idempotent");
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);
}

#[test]
fn failed_cleanup_is_retained_retried_and_blocks_session_driving() {
    use acacia_ecs::Resource;

    struct CleanupControl {
        calls: Arc<AtomicUsize>,
        fail: Arc<AtomicBool>,
    }
    impl Resource for CleanupControl {}

    fn managed_cleanup(world: &mut acacia_ecs::World) -> Result<(), String> {
        let control = world.resource::<CleanupControl>();
        control.calls.fetch_add(1, Ordering::SeqCst);
        if control.fail.load(Ordering::SeqCst) {
            Err("injected cleanup failure".to_string())
        } else {
            Ok(())
        }
    }

    let world = falling_body_world(10.0);
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&world, Path::new(".")).unwrap();

    let cleanup_calls = Arc::new(AtomicUsize::new(0));
    let cleanup_fails = Arc::new(AtomicBool::new(true));
    let shutdown_calls = Arc::new(AtomicUsize::new(0));
    {
        let session = backend
            .session
            .as_mut()
            .expect("session active after enter");
        session.app.add_resource(CleanupControl {
            calls: cleanup_calls.clone(),
            fail: cleanup_fails.clone(),
        });
        session.app.set_managed_cleanup_for_tests(managed_cleanup);
        let shutdown_calls = shutdown_calls.clone();
        session
            .app
            .add_shutdown_hook("retry-cleanup-test-counter", move |_| {
                shutdown_calls.fetch_add(1, Ordering::SeqCst);
                Ok(())
            });
    }

    let error = backend
        .exit()
        .expect_err("failed managed cleanup must retain the session owner");
    assert!(matches!(error, PlayError::Backend(_)));
    assert!(backend.is_active());
    assert!(!backend.scripts_loaded());
    assert!(backend.session.is_none());
    assert!(backend.cleanup_pending.is_some());
    assert_eq!(cleanup_calls.load(Ordering::SeqCst), 1);
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 0);

    assert!(matches!(backend.step(1), Err(PlayError::Backend(_))));
    assert!(matches!(backend.snapshot(), Err(PlayError::Backend(_))));
    assert!(matches!(
        backend.set_viewport_size(640, 360),
        Err(PlayError::Backend(_))
    ));
    assert!(matches!(
        backend.input_debug_state(),
        Err(PlayError::Backend(_))
    ));
    assert!(matches!(
        backend.ui_canvas_snapshots(),
        Err(PlayError::Backend(_))
    ));
    assert!(matches!(
        backend.enter(&world, Path::new(".")),
        Err(PlayError::Backend(_))
    ));
    assert_eq!(cleanup_calls.load(Ordering::SeqCst), 1);

    cleanup_fails.store(false, Ordering::SeqCst);
    backend
        .exit()
        .expect("a later exit should retry and complete cleanup");
    assert!(!backend.is_active());
    assert!(backend.cleanup_pending.is_none());
    assert_eq!(cleanup_calls.load(Ordering::SeqCst), 2);
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);

    backend.exit().expect("completed cleanup is idempotent");
    assert_eq!(cleanup_calls.load(Ordering::SeqCst), 2);
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);
}

#[test]
fn terminal_app_shutdown_failure_releases_the_backend_session() {
    let world = falling_body_world(10.0);
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&world, Path::new(".")).unwrap();

    let shutdown_calls = Arc::new(AtomicUsize::new(0));
    {
        let observed_shutdowns = shutdown_calls.clone();
        backend
            .session
            .as_mut()
            .expect("session active after enter")
            .app
            .add_shutdown_hook("terminal-backend-failure", move |_| {
                observed_shutdowns.fetch_add(1, Ordering::SeqCst);
                Err("injected terminal shutdown failure".to_string())
            });
    }

    let error = backend
        .exit()
        .expect_err("App shutdown failure must be surfaced");

    assert!(
        error
            .to_string()
            .contains("injected terminal shutdown failure"),
        "got: {error}"
    );
    assert!(!backend.is_active());
    assert!(backend.session.is_none());
    assert!(backend.cleanup_pending.is_none());
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);

    backend.exit().expect("terminal failure released ownership");
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);
}

#[test]
fn failed_enter_finalization_combines_terminal_failure_and_retains_only_cleanup() {
    fn cleanup_fails(_world: &mut acacia_ecs::World) -> Result<(), String> {
        Err("injected enter cleanup failure".to_string())
    }

    fn cleanup_succeeds(_world: &mut acacia_ecs::World) -> Result<(), String> {
        Ok(())
    }

    let shutdown_calls = Arc::new(AtomicUsize::new(0));
    let mut app = App::new();
    let observed_shutdowns = shutdown_calls.clone();
    app.add_shutdown_hook("enter-terminal-failure", move |_| {
        observed_shutdowns.fetch_add(1, Ordering::SeqCst);
        Err("injected enter shutdown failure".to_string())
    });
    let app = OwnedApp::new(app);
    let mut backend = RuntimePlayBackend::new();

    let error = backend.finish_failed_enter(
        app,
        false,
        PlayError::backend("injected enter preparation failure"),
    );
    let message = error.to_string();

    assert!(
        message.contains("injected enter preparation failure"),
        "got: {message}"
    );
    assert!(
        message.contains("injected enter shutdown failure"),
        "got: {message}"
    );
    assert!(!backend.is_active());
    assert!(backend.cleanup_pending.is_none());
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);

    let mut app = OwnedApp::new(App::new());
    app.set_managed_cleanup_for_tests(cleanup_fails);
    let error = backend.finish_failed_enter(
        app,
        false,
        PlayError::backend("injected retryable enter failure"),
    );

    assert!(
        error.to_string().contains("injected enter cleanup failure"),
        "got: {error}"
    );
    assert!(backend.is_active());
    assert!(backend.cleanup_pending.is_some());

    backend
        .cleanup_pending
        .as_mut()
        .expect("retryable enter cleanup is retained")
        .app
        .set_managed_cleanup_for_tests(cleanup_succeeds);
    backend.exit().expect("retained cleanup can be retried");
    assert!(!backend.is_active());
}

#[test]
fn cleanup_retry_that_reaches_shutdown_failure_releases_the_session() {
    use acacia_ecs::Resource;

    struct CleanupControl {
        calls: Arc<AtomicUsize>,
        fail: Arc<AtomicBool>,
    }
    impl Resource for CleanupControl {}

    fn managed_cleanup(world: &mut acacia_ecs::World) -> Result<(), String> {
        let control = world.resource::<CleanupControl>();
        control.calls.fetch_add(1, Ordering::SeqCst);
        if control.fail.load(Ordering::SeqCst) {
            Err("injected retryable cleanup failure".to_string())
        } else {
            Ok(())
        }
    }

    let world = falling_body_world(10.0);
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&world, Path::new(".")).unwrap();

    let cleanup_calls = Arc::new(AtomicUsize::new(0));
    let cleanup_fails = Arc::new(AtomicBool::new(true));
    let shutdown_calls = Arc::new(AtomicUsize::new(0));
    {
        let session = backend
            .session
            .as_mut()
            .expect("session active after enter");
        session.app.add_resource(CleanupControl {
            calls: cleanup_calls.clone(),
            fail: cleanup_fails.clone(),
        });
        session.app.set_managed_cleanup_for_tests(managed_cleanup);
        let observed_shutdowns = shutdown_calls.clone();
        session
            .app
            .add_shutdown_hook("retry-terminal-failure", move |_| {
                observed_shutdowns.fetch_add(1, Ordering::SeqCst);
                Err("injected shutdown failure after cleanup".to_string())
            });
    }

    backend
        .exit()
        .expect_err("first cleanup attempt must remain retryable");
    assert!(backend.is_active());
    assert!(backend.cleanup_pending.is_some());
    assert_eq!(cleanup_calls.load(Ordering::SeqCst), 1);
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 0);

    cleanup_fails.store(false, Ordering::SeqCst);
    let error = backend
        .exit()
        .expect_err("terminal App shutdown failure must be surfaced after cleanup");

    assert!(
        error
            .to_string()
            .contains("injected shutdown failure after cleanup"),
        "got: {error}"
    );
    assert!(!backend.is_active());
    assert!(backend.cleanup_pending.is_none());
    assert_eq!(cleanup_calls.load(Ordering::SeqCst), 2);
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);
}

#[test]
fn apply_node_updates_live_transform_and_active_state() {
    let world = falling_body_world(4.0);
    let node_id = world.nodes[0].id;
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&world, Path::new(".")).unwrap();

    let mut edit = world.nodes[0].clone();
    let transform = edit.transform_3d.as_mut().unwrap();
    transform.position = [1.0, 2.0, 3.0];
    edit.components.insert(
        "acacia.core.Disabled".to_string(),
        toml::Value::Table(toml::Table::new()),
    );
    backend.apply_node(&edit).unwrap();

    {
        let session = backend.session.as_ref().unwrap();
        let entity = session.app.world.lookup_by_id(node_id).unwrap();
        let live_transform = session
            .app
            .world
            .get_component::<LocalTransform3D>(entity)
            .unwrap();
        assert_eq!(live_transform.position.to_array(), [1.0, 2.0, 3.0]);
        assert!(!session.app.world.is_active_in_hierarchy(entity));
    }

    edit.components.remove("acacia.core.Disabled");
    backend.apply_node(&edit).unwrap();

    let session = backend.session.as_ref().unwrap();
    let entity = session.app.world.lookup_by_id(node_id).unwrap();
    assert!(session.app.world.is_active_in_hierarchy(entity));
}

#[test]
fn apply_node_rejects_short_disabled_component_key() {
    let world = falling_body_world(4.0);
    let node_id = world.nodes[0].id;
    let mut backend = RuntimePlayBackend::new();
    backend.enter(&world, Path::new(".")).unwrap();

    let mut edit = world.nodes[0].clone();
    edit.components.insert(
        "Disabled".to_string(),
        toml::Value::Table(toml::Table::new()),
    );

    let err = backend
        .apply_node(&edit)
        .expect_err("short Disabled component key must be rejected");
    assert!(matches!(err, PlayError::Backend(message) if message.contains("acacia.core.Disabled")));

    let session = backend.session.as_ref().unwrap();
    let entity = session.app.world.lookup_by_id(node_id).unwrap();
    assert!(session.app.world.is_active_in_hierarchy(entity));
}

#[test]
fn authoring_world_drops_unknown_components_with_warnings() {
    use acacia_node::{NodeData, NodeDimension, NodeHeader, NodeSettings, Transform3DData};

    let mut components = toml::Table::new();
    components.insert(
        "MadeUpComponent".to_string(),
        toml::Value::Table(toml::Table::new()),
    );
    let world = NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "AuthoringWorld".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: "Lonely".to_string(),
            order: 0,
            parent: None,
            dimension: Some(NodeDimension::D3.as_serialized_key().to_string()),
            transform_3d: Some(Transform3DData::default()),
            transform_2d: None,
            components,
            scripts: toml::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    };

    let mut backend = RuntimePlayBackend::new();
    let result = backend.enter(&world, Path::new(".")).unwrap();

    assert!(result
        .logs
        .iter()
        .any(|log| log.message.contains("MadeUpComponent")));

    // Despite the dropped component, the node still loads and reads back.
    let snapshot = backend.snapshot().unwrap();
    assert_eq!(snapshot.nodes.len(), 1);
}

#[test]
fn enter_errors_after_app_construction_shutdown_once() {
    let world = falling_body_world(4.0);
    let malformed_project = tempfile::tempdir().unwrap();
    std::fs::write(malformed_project.path().join("acacia.toml"), "not = [valid").unwrap();

    OwnedApp::reset_shutdown_count_for_tests();
    let mut backend = RuntimePlayBackend::new();
    let error = backend
        .enter(&world, malformed_project.path())
        .expect_err("invalid project config should fail after App construction");
    assert!(error
        .to_string()
        .contains("failed to load project manifest"));
    assert_eq!(OwnedApp::shutdown_count_for_tests(), 1);
    assert!(!backend.is_active());

    let mut duplicate_world = two_root_world();
    duplicate_world.nodes[1].id = duplicate_world.nodes[0].id;
    OwnedApp::reset_shutdown_count_for_tests();
    let mut backend = RuntimePlayBackend::new();
    let error = backend
        .enter(&duplicate_world, Path::new("."))
        .expect_err("duplicate node ids should fail during live-world load");
    assert!(error.to_string().contains("world load failed"));
    assert_eq!(OwnedApp::shutdown_count_for_tests(), 1);
    assert!(!backend.is_active());
}

#[test]
fn authored_scripts_require_compiled_script_output() {
    let world = authored_script_world();

    let mut backend = RuntimePlayBackend::new();
    let err = backend
        .enter(&world, Path::new("."))
        .expect_err("scripted worlds must not enter play without compiled scripts");

    assert!(
        err.to_string()
            .contains("compiled scripts are not available"),
        "unexpected error: {err}"
    );
    assert!(!backend.is_active());
}

#[test]
fn authored_scripts_reject_incomplete_compiled_metadata() {
    let project = tempfile::tempdir().unwrap();
    let scripts_dir = project.path().join(SCRIPTS_DIR);
    std::fs::create_dir_all(&scripts_dir).unwrap();
    std::fs::write(scripts_dir.join("Game.runtimeconfig.json"), "{}").unwrap();

    let mut backend = RuntimePlayBackend::new();
    let error = backend
        .enter(&authored_script_world(), project.path())
        .expect_err("play must reject a managed payload without strict field metadata");
    assert!(
        error.to_string().contains("compiled script metadata")
            && error.to_string().contains("missing script field map"),
        "unexpected error: {error}"
    );
    assert!(!backend.is_active());
}

#[test]
fn scripts_in_nested_node_assets_require_compiled_output() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets/node-assets");
    std::fs::create_dir_all(&asset_dir).unwrap();
    std::fs::write(
        asset_dir.join("scripted.acacia"),
        r#"[node_file]
id = "10000000-0000-0000-0000-000000000001"
name = "ScriptedAsset"
format_version = 1

[[node]]
id = "20000000-0000-0000-0000-000000000001"
name = "ScriptedChild"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts."Game.NestedScript"]
"#,
    )
    .unwrap();
    let world: NodeFile = toml::from_str(
        r#"[node_file]
id = "30000000-0000-0000-0000-000000000001"
name = "InstanceWorld"
format_version = 1

[[node]]
id = "40000000-0000-0000-0000-000000000001"
name = "Instance"
order = 0
dimension = "3d"
instance = "assets/node-assets/scripted.acacia"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#,
    )
    .unwrap();

    let mut backend = RuntimePlayBackend::new();
    let error = backend
        .enter(&world, project.path())
        .expect_err("nested authored scripts must not be dropped into physics-only play");
    assert!(
        error
            .to_string()
            .contains("compiled scripts are not available"),
        "unexpected error: {error}"
    );
    assert!(!backend.is_active());
}

#[test]
fn unresolved_renderers_get_preview_placeholder_geometry() {
    let mut app = RuntimePlayBackend::build_render_app();
    let entity = app.world.spawn();
    let material = MaterialId(AssetId::new());
    app.world.add_component(
        entity,
        MeshRenderer {
            material,
            ..Default::default()
        },
    );

    super::render_preview::inject_placeholder_geometry(&mut app.world);

    let filter = app
        .world
        .get_component::<MeshFilter>(entity)
        .expect("placeholder mesh filter should be added");
    assert!(filter.mesh.get().is_some());
    let store = app
        .world
        .get_resource::<MaterialStore>()
        .expect("render app should register a material store");
    assert!(store.contains(material));
}

#[test]
fn double_enter_and_inactive_calls_error() {
    let world = falling_body_world(5.0);
    let mut backend = RuntimePlayBackend::new();

    // step/snapshot before enter are errors.
    assert!(matches!(backend.step(1), Err(PlayError::NotActive)));
    assert!(matches!(backend.snapshot(), Err(PlayError::NotActive)));

    backend.enter(&world, Path::new(".")).unwrap();
    assert!(matches!(
        backend.enter(&world, Path::new(".")),
        Err(PlayError::AlreadyActive)
    ));

    let shutdown_calls = Arc::new(AtomicUsize::new(0));
    {
        let shutdown_calls = shutdown_calls.clone();
        backend
            .session
            .as_mut()
            .expect("session remains active")
            .app
            .add_shutdown_hook("double-exit-test-counter", move |_| {
                shutdown_calls.fetch_add(1, Ordering::SeqCst);
                Ok(())
            });
    }
    backend.exit().unwrap();
    backend.exit().unwrap();
    assert!(!backend.is_active());
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);
    assert!(matches!(backend.snapshot(), Err(PlayError::NotActive)));
}

/// Build the sibling `acacia-dylib` cdylib fixture `<name>` and return its crate
/// directory (an absolute path a project manifest can point `[native_plugins]`
/// at). Mirrors the fixture build helpers in `acacia-dylib`/`acacia-runtime`.
fn build_dylib_fixture(name: &str) -> std::path::PathBuf {
    let fixture_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("acacia-dylib")
        .join("tests")
        .join("fixtures")
        .join(name);
    let output = std::process::Command::new(env!("CARGO"))
        .arg("build")
        .current_dir(&fixture_dir)
        .env_remove("CARGO_TARGET_DIR")
        .output()
        .unwrap_or_else(|err| panic!("failed to build fixture `{name}`: {err}"));
    assert!(
        output.status.success(),
        "cargo build failed for fixture `{name}`:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    fixture_dir
}

/// A project that declares a native plugin whose dev dylib has not been built
/// must fail to enter play with a fatal, actionable error - and leave the editor
/// with no active session (never crash it). This proves the manifest resolution
/// and the editor-side surfacing of `setup_native_play_plugins`'s hard error.
#[test]
fn enter_with_unbuilt_native_plugin_fails_actionably() {
    let project = tempfile::tempdir().unwrap();
    let plugin_dir = project.path().join("plugins/ghost");
    std::fs::create_dir_all(&plugin_dir).unwrap();
    std::fs::write(
        plugin_dir.join("Cargo.toml"),
        "[package]\nname = \"ghost\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    write_test_manifest(
        project.path(),
        &[],
        "\n[native_plugins]\nghost = { path = \"plugins/ghost\" }\n",
    );

    let mut backend = RuntimePlayBackend::new();
    let err = backend
        .enter(&falling_body_world(10.0), project.path())
        .expect_err("an unbuilt native plugin must block entering play");
    let message = err.to_string();
    assert!(
        message.contains("ghost")
            && message.contains("no compiled dylib")
            && message.contains("cargo build"),
        "the error must name the plugin and tell the user to build it: {message}"
    );
    assert!(
        !backend.is_active(),
        "a failed native-plugin load must not leave play active"
    );
}

/// A project that declares a built native plugin loads it into the live play
/// session (the plain fixture is script-less, so it stays in the registry), logs
/// the load, and - after Stop - loads it again on replay into the fresh session.
#[test]
fn enter_loads_built_native_plugin_and_replays() {
    let fixture_dir = build_dylib_fixture("test-plugin");
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(
        project.path(),
        &[],
        &format!(
            "\n[native_plugins]\ndemo = {{ path = {:?} }}\n",
            fixture_dir.to_str().unwrap()
        ),
    );

    let mut backend = RuntimePlayBackend::new();
    let result = backend
        .enter(&falling_body_world(10.0), project.path())
        .expect("a project with a built native plugin should enter play");
    assert!(backend.is_active());
    assert!(
        result
            .logs
            .iter()
            .any(|log| log.message.contains("native plugin 'test-plugin'")),
        "entering play must log the loaded native plugin, got {:?}",
        result.logs
    );
    {
        let session = backend.session.as_ref().unwrap();
        assert!(
            session
                .app
                .world
                .get_resource::<acacia_app::app::DylibRegistry>()
                .expect("a native-plugin play session has a dylib registry")
                .is_loaded("test_plugin"),
            "the built native plugin must be loaded into the live play session"
        );
    }

    // Stop, then replay: a second session loads the plugin again into its fresh
    // world (the per-session App and its registry are rebuilt from scratch).
    backend.exit().unwrap();
    assert!(!backend.is_active());
    backend
        .enter(&falling_body_world(10.0), project.path())
        .expect("replaying should load the native plugin again");
    let session = backend.session.as_ref().unwrap();
    assert!(
        session
            .app
            .world
            .get_resource::<acacia_app::app::DylibRegistry>()
            .expect("registry present on replay")
            .is_loaded("test_plugin"),
        "replay must reload the native plugin into the fresh session"
    );
}
