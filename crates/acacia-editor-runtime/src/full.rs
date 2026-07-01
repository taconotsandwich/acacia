//! Live-engine play backend for the headless editor.
//!
//! Implements [`acacia_editor::play::PlayModeBackend`] by owning a windowless
//! [`acacia_app::App`]. Loading a world, ticking frames, and reading state back
//! all run against a real ECS world, so an agent driving the editor host can
//! verify that edits actually behave at runtime — not just that they were
//! recorded. It can additionally render a world to an image offscreen
//! ([`render_frame`](PlayModeBackend::render_frame)) — a headless "screenshot",
//! no window required — so an agent can *see* what it is building.
//!
//! ## Two tiers
//!
//! - **Physics-only** ([`RuntimePlayBackend::build_app`]): the node runtime plus
//!   physics, no window/render and no C#. Physics steps at a fixed internal
//!   timestep (`PhysicsConfig::fixed_timestep`), and with no `FixedTimestep`
//!   resource installed the scheduler runs the `FixedUpdate` phase exactly once
//!   per frame (see `acacia_ecs::schedule::Schedule::run_fixed_update`). One
//!   [`step`](PlayModeBackend::step) therefore advances the simulation by one
//!   fixed tick **independent of wall-clock time**, so repeated runs of the same
//!   world produce identical results.
//! - **Scripting** ([`RuntimePlayBackend::build_scripting_app`]): adds the CoreCLR
//!   managed runtime so a project's C# scripts run during play, used when the
//!   project has been built. This tier also adds `MinimalPlugins`, whose
//!   `update_time_system` advances `Time` from the wall clock so scripts see a
//!   real frame delta — so the **scripting tier is not deterministic** across
//!   runs the way the physics-only tier is. The CoreCLR runtime is process-global
//!   and initialized once; each editor play session loads its gameplay assembly
//!   into a fresh collectible managed context and tears it down on Stop.

use std::path::Path;

#[cfg(test)]
use acacia_app::load_all_settings;
use acacia_app::App;
use acacia_editor::play::PlayError;
#[cfg(test)]
use acacia_editor::play::PlayModeBackend;
#[cfg(test)]
use acacia_node::{save_world_node, NodeComponentRegistry, NodeFile};

mod app_stack;
mod backend;
mod input;
mod logs;
mod navmesh;
mod offscreen_render;
mod project_config;
mod render_preview;
mod script_command;
mod script_reload;
mod session;
mod ui_bridge;
mod viewport;
mod world_node;

pub use input::RuntimeInputDebugState;
use session::{PlaySession, ScriptingState};
pub use ui_bridge::RuntimeUiCanvasSnapshot;

/// Build output directory the editor's `BuildScripts` route writes to, relative
/// to the project root.
const SCRIPTS_DIR: &str = "build/editor/debug/scripts-native";
const DEFAULT_PLAY_VIEWPORT_WIDTH: u32 = 1280;
const DEFAULT_PLAY_VIEWPORT_HEIGHT: u32 = 720;

/// A [`PlayModeBackend`] backed by a live headless engine `App`.
pub struct RuntimePlayBackend {
    session: Option<PlaySession>,
    viewport_width: u32,
    viewport_height: u32,
    viewport_resized_pending: bool,
}

impl std::fmt::Debug for RuntimePlayBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RuntimePlayBackend")
            .field("active", &self.session.is_some())
            .finish()
    }
}

impl Default for RuntimePlayBackend {
    fn default() -> Self {
        Self {
            session: None,
            viewport_width: DEFAULT_PLAY_VIEWPORT_WIDTH,
            viewport_height: DEFAULT_PLAY_VIEWPORT_HEIGHT,
            viewport_resized_pending: true,
        }
    }
}

impl RuntimePlayBackend {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn input_debug_state(&self) -> Result<RuntimeInputDebugState, PlayError> {
        let session = self.session.as_ref().ok_or(PlayError::NotActive)?;
        input::debug_state(session)
    }

    #[cfg(feature = "editor-package-acacia-render")]
    fn viewport_size(&self) -> (u32, u32) {
        (self.viewport_width.max(1), self.viewport_height.max(1))
    }

    /// Build the physics-only simulation `App`: a windowless world with the node
    /// runtime and physics. No `FixedTimestep` resource is installed, so
    /// `FixedUpdate` runs once per frame for deterministic stepping.
    fn build_app() -> App {
        app_stack::build_physics_app()
    }

    /// Build a windowless render-capable `App`: the node runtime plus the
    /// offscreen render stack (render graph, GPU device + stores, unlit
    /// pipeline). No winit/surface — frames are rendered to a texture and read
    /// back. Used by [`render_frame`](PlayModeBackend::render_frame) to produce a
    /// headless screenshot of a world.
    #[cfg(all(test, feature = "editor-package-acacia-render"))]
    fn build_render_app() -> App {
        app_stack::build_render_app()
    }

    /// Build the scripting-enabled `App`: physics plus the managed scripting
    /// runtime (`MinimalPlugins` supplies `Time` so scripts see a frame delta),
    /// native script API plugins, and the console plugin so C# `Debug.Log`
    /// output can be drained.
    fn build_scripting_app() -> App {
        app_stack::build_scripting_app()
    }

    fn apply_project_engine_packages(_app: &mut App, project_root: &Path) -> Result<(), PlayError> {
        project_config::apply_engine_packages(_app, project_root)
    }

    fn configure_play_persistence(app: &mut App, project_root: &Path) -> Result<(), PlayError> {
        project_config::configure_play_persistence(app, project_root)
    }

    /// Load and attach the project's built C# scripts into `app`, wiring console
    /// log capture. Returns `Ok(Some(state))` when managed scripts loaded,
    /// `Ok(None)` when there was no managed assembly, or `Err` on failure.
    fn setup_scripting(
        app: &mut App,
        scripts_dir: &Path,
    ) -> Result<Option<ScriptingState>, String> {
        app_stack::setup_scripting(app, scripts_dir)
    }

    pub fn ui_canvas_snapshots(&self) -> Result<Vec<RuntimeUiCanvasSnapshot>, PlayError> {
        let session = self.session.as_ref().ok_or(PlayError::NotActive)?;
        ui_bridge::canvas_snapshots(session)
    }
}

#[cfg(test)]
mod tests {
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
    use acacia_physics::{Collider, Rigidbody3D};
    #[cfg(feature = "editor-package-acacia-render")]
    use acacia_render::components::{MaterialId, MeshFilter, MeshRenderer};
    use uuid::Uuid;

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
        app.world.add_component(entity, Collider::sphere(0.5));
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

    #[test]
    fn enter_configures_project_scoped_persistence() {
        let project = tempfile::tempdir().unwrap();
        write_test_manifest(project.path(), &["acacia-storage"], "");
        let mut backend = RuntimePlayBackend::new();
        let world = two_root_world();

        backend.enter(&world, project.path()).unwrap();
        let session = backend.session.as_mut().unwrap();
        let manager = session
            .app
            .world
            .get_resource::<acacia_asset::PersistenceManager>()
            .expect("play mode must install explicit persistence");
        assert_eq!(manager.max_save_slots(), 10);

        let mut data = toml::value::Table::new();
        data.insert("score".to_string(), toml::Value::Integer(9));
        manager.write_save(0, 1, data, Default::default()).unwrap();

        assert!(
            project
                .path()
                .join(".acacia/play-user-data/saves/slot_0.toml")
                .exists(),
            "play mode saves must go to project-local user data, not a global fallback path"
        );
    }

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
                .get_resource::<acacia_asset::PersistenceManager>()
                .is_none(),
            "play mode must not install persistence unless the project enables the persistence package"
        );
    }

    #[test]
    fn enter_uses_manifest_save_slot_limit() {
        let project = tempfile::tempdir().unwrap();
        write_test_manifest(
            project.path(),
            &["acacia-storage"],
            "[persistence]\nmax_save_slots = 2\n",
        );
        let mut backend = RuntimePlayBackend::new();

        backend.enter(&two_root_world(), project.path()).unwrap();

        let session = backend.session.as_ref().unwrap();
        let manager = session
            .app
            .world
            .get_resource::<acacia_asset::PersistenceManager>()
            .expect("play mode must install explicit persistence");
        assert_eq!(manager.max_save_slots(), 2);
    }

    #[test]
    fn enter_rejects_protected_persistence_without_downgrading() {
        let project = tempfile::tempdir().unwrap();
        write_test_manifest(
            project.path(),
            &["acacia-storage"],
            "[persistence]\nencryption = \"aes-256-gcm\"\n",
        );
        let mut backend = RuntimePlayBackend::new();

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
        RuntimePlayBackend::apply_project_engine_packages(&mut scripting_app, project.path())
            .unwrap();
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
        let settings_dir = project.path().join("ProjectSettings");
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
        let settings_dir = project.path().join("ProjectSettings");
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

        // No ProjectSettings/ at all: play still starts and the world keeps the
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
    fn panic_in_step_is_caught_and_ends_session() {
        use acacia_ecs::system::param::ResMut;
        use acacia_ecs::{Phase, Resource};

        struct PanicMarker;
        impl Resource for PanicMarker {}
        fn boom_system(_m: ResMut<PanicMarker>) {
            panic!("script went boom");
        }

        let world = falling_body_world(10.0);
        let mut backend = RuntimePlayBackend::new();
        backend.enter(&world, Path::new(".")).unwrap();
        assert!(backend.is_active());

        // Inject a panicking system into the live session's app, then step. The
        // Layer-1 guard must catch it rather than abort the test process.
        {
            let session = backend
                .session
                .as_mut()
                .expect("session active after enter");
            session.app.add_resource(PanicMarker);
            session.app.add_system(Phase::Update, boom_system);
        }

        let err = backend
            .step(1)
            .expect_err("a panicking tick must yield Err, not abort");
        assert!(
            matches!(err, PlayError::Backend(_)),
            "expected a Backend error carrying the panic, got {err:?}"
        );

        // The session is torn down so the editor stops driving a poisoned world.
        assert!(!backend.is_active());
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
        assert!(
            matches!(err, PlayError::Backend(message) if message.contains("acacia.core.Disabled"))
        );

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
    fn authored_scripts_require_compiled_script_output() {
        use acacia_node::{NodeData, NodeDimension, NodeHeader, NodeSettings, Transform3DData};

        let mut scripts = toml::Table::new();
        scripts.insert(
            "SomeScript".to_string(),
            toml::Value::Table(toml::Table::new()),
        );
        let world = NodeFile {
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
                instance: None,
                overrides: None,
            }],
        };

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

        backend.exit().unwrap();
        assert!(!backend.is_active());
        assert!(matches!(backend.snapshot(), Err(PlayError::NotActive)));
    }
}
