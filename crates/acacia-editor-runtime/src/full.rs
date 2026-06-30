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

#[cfg(feature = "editor-package-acacia-input")]
use std::collections::BTreeSet;

use acacia_api_desc::{DescriptorId, DescriptorKey};
use acacia_app::console_plugin::{LogReceiverResource, LogStoreResource};
use acacia_app::{load_all_settings, App, ConsolePlugin, LayerSettings, MinimalPlugins};
use acacia_console::{LogLevel, LogSource};
#[cfg(any(
    feature = "editor-package-acacia-render",
    feature = "editor-package-acacia-ui"
))]
use acacia_core::AssetId;
use acacia_core::Entity;
#[cfg(feature = "editor-package-acacia-render")]
use acacia_ecs::GlobalTransform3D;
use acacia_ecs::{
    DynamicFieldValue, DynamicScriptFields, LocalTransform2D, LocalTransform3D,
    PendingScriptFields, ScriptTypeId, ScriptTypeMap, World,
};
use acacia_editor::play::{
    NavBakeParams, NavBakeReport, PlayError, PlayLog, PlayLogLevel, PlayModeBackend,
    PlayStepResult, RenderedFrame, ScriptReloadMode, ScriptReloadResult,
};
#[cfg(feature = "editor-package-acacia-render")]
use acacia_gpu::{read_texture_rgba8, GpuDevice, GpuPlugin, TextureStore};
#[cfg(feature = "editor-package-acacia-input")]
use acacia_input::{ControlId, InputResource};
#[cfg(any(
    feature = "editor-package-acacia-render",
    feature = "editor-package-acacia-ui"
))]
use acacia_loader::Handle;
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_loader::{AssetLoader, LoadContext};
#[cfg(feature = "editor-package-acacia-render")]
use acacia_material::{MaterialStore, UnlitMaterial, UnlitPlugin};
#[cfg(feature = "editor-package-acacia-render")]
use acacia_mesh::{cube_mesh, Mesh};
use acacia_node::file::{
    component_storage_key, decode_component_fields, encode_component_payload,
    try_decode_component_payload,
};
use acacia_node::{
    expand_project_node_instances, load_node_file_into_world, save_world_node,
    script_fields_without_metadata, script_table_enabled, NodeComponentDescriptor,
    NodeComponentRegistry, NodeData, NodeFile, NodePlugin,
};
#[cfg(any(
    feature = "editor-package-acacia-physics2d",
    feature = "editor-package-acacia-physics3d"
))]
use acacia_physics::PhysicsPlugin;
use acacia_project::manifest::{ManifestError, ProjectManifest};
#[cfg(feature = "editor-package-acacia-render")]
use acacia_render::components::{MaterialId, MeshFilter, MeshRenderer};
#[cfg(feature = "editor-package-acacia-render")]
use acacia_render::frame_target::FrameTargetDescriptor;
#[cfg(feature = "editor-package-acacia-render")]
use acacia_render::{RenderGraphPlugin, ScreenSize};
use acacia_scripting::field_map::{dynamic_toml_to_binary, FieldMapResource};
use acacia_scripting::ScriptingPlugin;
use acacia_scripting_ffi::ffi::debug::{init_log_collector, set_current_frame};
#[cfg(feature = "editor-package-acacia-render")]
use acacia_window::{CurrentRenderWindow, WindowCommands, WindowState, Windows, PRIMARY_WINDOW_ID};
use glam::{Quat, Vec2, Vec3};
use uuid::Uuid;

/// Build output directory the editor's `BuildScripts` route writes to, relative
/// to the project root.
const SCRIPTS_DIR: &str = "build/editor/debug/scripts-native";
const DEFAULT_PLAY_VIEWPORT_WIDTH: u32 = 1280;
const DEFAULT_PLAY_VIEWPORT_HEIGHT: u32 = 720;

#[derive(Clone)]
#[cfg(feature = "editor-package-acacia-ui")]
pub struct RuntimeUiCanvasSnapshot {
    pub node_id: Uuid,
    pub document: acacia_ui::UIDocument,
}

#[derive(Clone)]
#[cfg(not(feature = "editor-package-acacia-ui"))]
pub struct RuntimeUiCanvasSnapshot {
    pub node_id: Uuid,
}

/// A [`PlayModeBackend`] backed by a live headless engine `App`.
pub struct RuntimePlayBackend {
    session: Option<PlaySession>,
    viewport_width: u32,
    viewport_height: u32,
    viewport_resized_pending: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RuntimeInputDebugState {
    pub keyboard_down: Vec<String>,
    pub keyboard_held: Vec<String>,
    pub keyboard_up: Vec<String>,
    pub keyboard_text: String,
    pub mouse_down: Vec<String>,
    pub mouse_held: Vec<String>,
    pub mouse_up: Vec<String>,
    pub mouse_position: [f32; 2],
    pub mouse_delta: [f32; 2],
    pub pending_events: usize,
}

/// One active play session: the live world plus the identity needed to read it
/// back into a [`NodeFile`].
struct PlaySession {
    app: App,
    node_id: Uuid,
    node_name: String,
    entities: Vec<Entity>,
    #[cfg(feature = "editor-package-acacia-input")]
    pending_input: PendingPlayInput,
    /// Frames advanced since `enter`, monotonic.
    frame: u64,
    /// `Some` when C# scripts are running; tracks the last drained console id.
    scripting: Option<ScriptingState>,
}

#[cfg(feature = "editor-package-acacia-input")]
#[derive(Clone, Debug, Default, PartialEq)]
struct PendingPlayInput {
    keyboard_held: BTreeSet<String>,
    keyboard_down: BTreeSet<String>,
    keyboard_up: BTreeSet<String>,
    keyboard_deferred_up: BTreeSet<String>,
    keyboard_text: String,
    mouse_held: BTreeSet<String>,
    mouse_down: BTreeSet<String>,
    mouse_up: BTreeSet<String>,
    mouse_deferred_up: BTreeSet<String>,
    mouse_position: Option<[f32; 2]>,
}

#[cfg(feature = "editor-package-acacia-input")]
impl PendingPlayInput {
    fn queue_keyboard_held(&mut self, keys: &[String]) {
        let desired = keys.iter().cloned().collect::<BTreeSet<_>>();
        let newly_pressed: Vec<String> = desired.difference(&self.keyboard_held).cloned().collect();
        for key in newly_pressed {
            self.keyboard_deferred_up.remove(&key);
            self.keyboard_down.insert(key.clone());
            self.keyboard_held.insert(key.clone());
        }
        let current = self.keyboard_held.clone();
        for key in current.difference(&desired) {
            if self.keyboard_down.contains(key) {
                self.keyboard_deferred_up.insert(key.clone());
            } else {
                self.keyboard_up.insert(key.clone());
                self.keyboard_held.remove(key);
            }
        }
    }

    fn queue_keyboard_text(&mut self, text: &str) {
        self.keyboard_text.push_str(text);
    }

    fn queue_pointer_held(&mut self, position: [f32; 2], buttons: &[String]) {
        let desired = buttons.iter().cloned().collect::<BTreeSet<_>>();
        self.mouse_position = Some(position);
        let newly_pressed: Vec<String> = desired.difference(&self.mouse_held).cloned().collect();
        for button in newly_pressed {
            self.mouse_deferred_up.remove(&button);
            self.mouse_down.insert(button.clone());
            self.mouse_held.insert(button.clone());
        }
        let current = self.mouse_held.clone();
        for button in current.difference(&desired) {
            if self.mouse_down.contains(button) {
                self.mouse_deferred_up.insert(button.clone());
            } else {
                self.mouse_up.insert(button.clone());
                self.mouse_held.remove(button);
            }
        }
    }

    fn pending_event_count(&self) -> usize {
        self.keyboard_down.len()
            + self.keyboard_up.len()
            + self.keyboard_deferred_up.len()
            + self.mouse_down.len()
            + self.mouse_up.len()
            + self.mouse_deferred_up.len()
            + usize::from(!self.keyboard_text.is_empty())
            + usize::from(self.mouse_position.is_some())
    }

    fn apply_to(&mut self, input: &mut InputResource) {
        input.raw_state.begin_frame();

        if let Some(position) = self.mouse_position {
            let previous = input.raw_state.mouse.position;
            input.raw_state.mouse.position = position;
            input.raw_state.mouse.delta = [position[0] - previous[0], position[1] - previous[1]];
        }

        input.raw_state.keyboard.held.clear();
        for key in &self.keyboard_held {
            let id = keyboard_control_id(input, key);
            input.raw_state.keyboard.held.insert(id);
        }
        for key in &self.keyboard_down {
            let id = keyboard_control_id(input, key);
            input.raw_state.keyboard.down_this_frame.insert(id);
        }
        for key in &self.keyboard_up {
            let id = keyboard_control_id(input, key);
            input.raw_state.keyboard.up_this_frame.insert(id);
        }
        if !self.keyboard_text.is_empty() {
            input.raw_state.keyboard.push_text(&self.keyboard_text);
        }

        input.raw_state.mouse.held.clear();
        for button in &self.mouse_held {
            let id = mouse_control_id(input, button);
            input.raw_state.mouse.held.insert(id);
        }
        for button in &self.mouse_down {
            let id = mouse_control_id(input, button);
            input.raw_state.mouse.down_this_frame.insert(id);
        }
        for button in &self.mouse_up {
            let id = mouse_control_id(input, button);
            input.raw_state.mouse.up_this_frame.insert(id);
        }

        input.resolve_current_raw_state();
        self.keyboard_down.clear();
        self.keyboard_up.clear();
        self.keyboard_text.clear();
        self.mouse_down.clear();
        self.mouse_up.clear();
        self.mouse_position = None;
        for key in std::mem::take(&mut self.keyboard_deferred_up) {
            self.keyboard_held.remove(&key);
            self.keyboard_up.insert(key);
        }
        for button in std::mem::take(&mut self.mouse_deferred_up) {
            self.mouse_held.remove(&button);
            self.mouse_up.insert(button);
        }
    }
}

#[cfg(feature = "editor-package-acacia-input")]
fn keyboard_control_id(input: &mut InputResource, key: &str) -> ControlId {
    ControlId(input.interner.intern(&format!("Keyboard/{key}")))
}

#[cfg(feature = "editor-package-acacia-input")]
fn mouse_control_id(input: &mut InputResource, button: &str) -> ControlId {
    ControlId(input.interner.intern(&format!("Mouse/{button}")))
}

#[cfg(feature = "editor-package-acacia-input")]
fn sorted_control_names<'a>(
    controls: impl IntoIterator<Item = &'a ControlId>,
    interner: &acacia_input::ControlPathInterner,
) -> Vec<String> {
    let mut names = controls
        .into_iter()
        .filter_map(|id| interner.resolve(id.0).map(str::to_string))
        .collect::<Vec<_>>();
    names.sort();
    names
}

#[cfg(feature = "editor-package-acacia-input")]
fn canonical_mouse_button_name(button: &str) -> Result<(), PlayError> {
    match button {
        "LeftButton" | "RightButton" | "MiddleButton" | "Button4" | "Button5" => Ok(()),
        other => Err(PlayError::backend(format!(
            "unknown mouse button '{other}'; expected LeftButton, RightButton, MiddleButton, Button4, or Button5"
        ))),
    }
}

/// Per-session managed-scripting state.
struct ScriptingState {
    /// Highest `LogStore` entry id already forwarded to the editor console, so
    /// each `step` only emits newly produced log lines.
    last_log_id: u64,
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
        #[cfg(not(feature = "editor-package-acacia-input"))]
        {
            let _ = self.session.as_ref().ok_or(PlayError::NotActive)?;
            return Err(PlayError::backend(
                "input state is not available in this editor build profile",
            ));
        }

        #[cfg(feature = "editor-package-acacia-input")]
        {
            let session = self.session.as_ref().ok_or(PlayError::NotActive)?;
            let input = session
                .app
                .world
                .get_resource::<InputResource>()
                .ok_or_else(|| {
                    PlayError::backend(
                    "this play session has no input state (only scripted sessions expose input)",
                )
                })?;
            let keyboard_down = sorted_control_names(
                input.raw_state.keyboard.down_this_frame.iter(),
                &input.interner,
            );
            let keyboard_held =
                sorted_control_names(input.raw_state.keyboard.held.iter(), &input.interner);
            let keyboard_up = sorted_control_names(
                input.raw_state.keyboard.up_this_frame.iter(),
                &input.interner,
            );
            let mouse_down = sorted_control_names(
                input.raw_state.mouse.down_this_frame.iter(),
                &input.interner,
            );
            let mouse_held =
                sorted_control_names(input.raw_state.mouse.held.iter(), &input.interner);
            let mouse_up =
                sorted_control_names(input.raw_state.mouse.up_this_frame.iter(), &input.interner);
            Ok(RuntimeInputDebugState {
                keyboard_down,
                keyboard_held,
                keyboard_up,
                keyboard_text: input.raw_state.keyboard.text_this_frame().to_string(),
                mouse_down,
                mouse_held,
                mouse_up,
                mouse_position: input.raw_state.mouse.position,
                mouse_delta: input.raw_state.mouse.delta,
                pending_events: session.pending_input.pending_event_count(),
            })
        }
    }

    #[cfg(feature = "editor-package-acacia-render")]
    fn viewport_size(&self) -> (u32, u32) {
        (self.viewport_width.max(1), self.viewport_height.max(1))
    }

    #[cfg(feature = "editor-package-acacia-render")]
    fn apply_viewport_size_to_world(world: &mut World, width: u32, height: u32, resized: bool) {
        let width = width.max(1);
        let height = height.max(1);
        world.insert_resource(ScreenSize { width, height });
        if world.get_resource::<WindowState>().is_none() {
            world.insert_resource(WindowState::default());
        }
        if world.get_resource::<WindowCommands>().is_none() {
            world.insert_resource(WindowCommands::default());
        }
        world.insert_resource(CurrentRenderWindow(PRIMARY_WINDOW_ID));
        if world.get_resource::<Windows>().is_none() {
            let primary = world
                .get_resource::<WindowState>()
                .cloned()
                .unwrap_or_default();
            world.insert_resource(Windows::from_primary(primary));
        }
        {
            let state = world.resource_mut::<WindowState>();
            state.id = PRIMARY_WINDOW_ID;
            state.resized = resized || state.width != width || state.height != height;
            state.width = width;
            state.height = height;
            state.minimized = false;
            state.focused = true;
        }
        let primary = world.resource::<WindowState>().clone();
        world.resource_mut::<Windows>().sync_primary_state(&primary);
    }

    #[cfg(feature = "editor-package-acacia-render")]
    fn clear_window_resize_flag(world: &mut World) {
        if let Some(state) = world.get_resource_mut::<WindowState>() {
            state.resized = false;
        }
        if let Some(windows) = world.get_resource_mut::<Windows>() {
            if let Some(state) = windows.get_mut(PRIMARY_WINDOW_ID) {
                state.resized = false;
            }
        }
    }

    /// Build the physics-only simulation `App`: a windowless world with the node
    /// runtime and physics. No `FixedTimestep` resource is installed, so
    /// `FixedUpdate` runs once per frame for deterministic stepping.
    fn build_app() -> App {
        let mut app = App::new();
        app.add_plugin(NodePlugin);
        #[cfg(any(
            feature = "editor-package-acacia-physics2d",
            feature = "editor-package-acacia-physics3d"
        ))]
        app.add_plugin(PhysicsPlugin);
        #[cfg(feature = "editor-package-acacia-ui")]
        app.add_plugin(acacia_ui::UiPlugin);
        // Register the VideoPlayer component/descriptor so a non-scripted world
        // carrying one is not dropped during canonicalization. This physics-only
        // backend has no render stack, so `video_world_system` early-returns (no
        // TextureStore/MaterialStore) -- the component round-trips but does not
        // decode here.
        #[cfg(feature = "editor-package-acacia-video")]
        app.add_plugin(acacia_video::VideoPlugin);
        // Register the layers provider so a later `load_all_settings` applies the
        // project's authored layer names and collision matrices to this world
        // (the physics plugin's `apply_collision_matrix` system reads the
        // `CollisionMatrices` bridge each fixed tick). The scripting tier gets
        // this from `MinimalPlugins`; the physics-only tier has no plugin group,
        // so register it here. `PhysicsConfig` is already registered by
        // `PhysicsPlugin`.
        app.register_settings::<LayerSettings>();
        app
    }

    /// Build a windowless render-capable `App`: the node runtime plus the
    /// offscreen render stack (render graph, GPU device + stores, unlit
    /// pipeline). No winit/surface — frames are rendered to a texture and read
    /// back. Used by [`render_frame`](PlayModeBackend::render_frame) to produce a
    /// headless screenshot of a world.
    #[cfg(feature = "editor-package-acacia-render")]
    fn build_render_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugin(NodePlugin);
        // RenderGraph resource + Camera3D/MeshFilter/MeshRenderer descriptors +
        // the transform-propagation system the renderer reads from.
        app.add_plugin(RenderGraphPlugin);
        // GpuDevice + TextureStore/BufferStore/... (no surface needed).
        app.add_plugin(GpuPlugin);
        // RenderPipeline + render_pipeline_system in Phase::Render.
        app.add_plugin(UnlitPlugin);
        // In-world video: the component/descriptor + world system that decodes
        // clips into runtime textures.
        #[cfg(feature = "editor-package-acacia-video")]
        app.add_plugin(acacia_video::VideoPlugin);
        #[cfg(feature = "editor-package-acacia-ui")]
        app.add_plugin(acacia_ui::UiPlugin);
        // After UiPlugin so the fullscreen cutscene splices before `ui_overlay`
        // (it draws over the rendered world, under the UI).
        #[cfg(feature = "editor-package-acacia-video")]
        app.add_plugin(acacia_video::VideoCutsceneRenderPlugin::ldr());
        // GlobalTransform3D is not auto-registered by the plugins above; the
        // renderer reads world-space transforms from it (registration is
        // idempotent if a plugin already did it).
        app.world
            .register_component::<GlobalTransform3D>("GlobalTransform3D");
        app
    }

    /// Build the scripting-enabled `App`: physics plus the managed scripting
    /// runtime (`MinimalPlugins` supplies `Time` so scripts see a frame delta),
    /// native script API plugins, and the console plugin so C# `Debug.Log`
    /// output can be drained.
    fn build_scripting_app() -> App {
        acacia_runtime::retain_managed_pinvoke_exports();
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugin(NodePlugin);
        app.add_plugin(ScriptingPlugin);
        app.add_plugin(ConsolePlugin);
        // The scripting input FFI (`Keyboard.Current.IsPressed`, etc.) reads raw
        // device state from an `InputResource`, and panics if the resource is
        // absent. We do not add the full `InputPlugin` (its poll system would
        // clear our injected edges); instead the backend drives `raw_state`
        // directly via `send_input`, acting as a virtual keyboard. Insert the
        // resource and register the settings provider so authored action maps
        // from ProjectSettings/input.acaciadata resolve in scripted PlayMode.
        #[cfg(feature = "editor-package-acacia-input")]
        {
            app.world.insert_resource(InputResource::new());
            app.register_settings::<acacia_input::InputSettings>();
        }
        app
    }

    /// Load a project manifest for editor play, treating missing manifests as
    /// empty package declarations for tests and scratch projects.
    fn load_project_manifest(
        project_root: &Path,
        context: &str,
    ) -> Result<ProjectManifest, PlayError> {
        let manifest = match ProjectManifest::load(project_root) {
            Ok(manifest) => manifest,
            Err(ManifestError::NotFound(_)) => ProjectManifest::default(),
            Err(err) => {
                return Err(PlayError::backend(format!(
                    "failed to load project manifest for {context}: {err}"
                )));
            }
        };
        Ok(manifest)
    }

    /// Apply runtime packages declared by the source project manifest before
    /// loading the authored world. This mirrors `acacia build`'s explicit
    /// `[engine.packages]` model for editor play.
    fn apply_project_engine_packages(_app: &mut App, project_root: &Path) -> Result<(), PlayError> {
        let manifest = Self::load_project_manifest(project_root, "play mode")?;
        let packages = manifest.resolve_engine_packages().map_err(|err| {
            PlayError::backend(format!(
                "failed to resolve engine packages for play mode: {err}"
            ))
        })?;
        let _ = &packages;
        #[cfg(any(
            feature = "editor-package-acacia-physics2d",
            feature = "editor-package-acacia-physics3d"
        ))]
        if packages.contains("acacia-physics2d") || packages.contains("acacia-physics3d") {
            _app.add_plugin(PhysicsPlugin);
        }
        #[cfg(all(
            feature = "editor-package-acacia-animation",
            not(feature = "editor-package-acacia-render3d")
        ))]
        if packages.contains("acacia-animation") {
            _app.add_plugin(acacia_animation::AnimationRuntimePlugin);
        }
        #[cfg(all(
            feature = "editor-package-acacia-animation",
            feature = "editor-package-acacia-render3d"
        ))]
        if packages.contains("acacia-animation") {
            if packages.contains("acacia-render3d") {
                _app.add_plugin(acacia_animation::AnimationPlugin);
            } else {
                _app.add_plugin(acacia_animation::AnimationRuntimePlugin);
            }
        }
        #[cfg(feature = "editor-package-acacia-audio")]
        if packages.contains("acacia-audio") {
            _app.add_plugin(acacia_audio::AudioPlugin::without_output());
        }
        #[cfg(feature = "editor-package-acacia-camera")]
        if packages.contains("acacia-camera") {
            _app.add_plugin(acacia_tween::TweenPlugin::default());
        }
        #[cfg(feature = "editor-package-acacia-ui")]
        if packages.contains("acacia-ui") {
            _app.add_plugin(acacia_ui::UiPlugin);
        }
        #[cfg(feature = "editor-package-acacia-video")]
        if packages.contains("acacia-video") {
            // Register the VideoPlayer component so scripts can resolve/drive it
            // via the FFI (Play/Pause/seek/SetClip). This backend has no render
            // stack, so `video_world_system` early-returns.
            _app.add_plugin(acacia_video::VideoPlugin);
        }
        #[cfg(feature = "editor-package-acacia-render2d")]
        if packages.contains("acacia-render2d") {
            if let Some(angle) = manifest.rendering_2d.isometric_angle {
                _app.add_resource(acacia_render2d::IsometricProjection::from_angle_degrees(
                    angle,
                ));
            }
            _app.add_plugin(acacia_render2d::SpritePlugin);
        }
        #[cfg(feature = "editor-package-acacia-physics2d")]
        if packages.contains("acacia-physics2d") {
            _app.add_plugin(acacia_physics2d::Physics2DPlugin);
        }
        #[cfg(feature = "editor-package-acacia-render2d")]
        if packages.contains("acacia-render2d") {
            _app.add_plugin(acacia_tilemap::TilemapPlugin);
        }

        Ok(())
    }

    fn configure_play_persistence(app: &mut App, project_root: &Path) -> Result<(), PlayError> {
        let manifest = Self::load_project_manifest(project_root, "play mode persistence")?;
        let packages = manifest.resolve_engine_packages().map_err(|err| {
            PlayError::backend(format!(
                "failed to resolve engine packages for play mode persistence: {err}"
            ))
        })?;
        if !packages.contains("acacia-storage") {
            return Ok(());
        }

        let encryption = manifest
            .persistence
            .encryption
            .parse::<acacia_asset::persistence::PersistenceEncryption>()
            .map_err(|err| {
                PlayError::backend(format!(
                    "invalid play mode persistence encryption config: {err}"
                ))
            })?;
        let integrity = manifest
            .persistence
            .integrity
            .parse::<acacia_asset::persistence::PersistenceIntegrity>()
            .map_err(|err| {
                PlayError::backend(format!(
                    "invalid play mode persistence integrity config: {err}"
                ))
            })?;
        if encryption != acacia_asset::persistence::PersistenceEncryption::None
            || integrity != acacia_asset::persistence::PersistenceIntegrity::None
        {
            return Err(PlayError::backend(
                "editor play mode persistence does not support protected save data yet; set persistence encryption and integrity to 'none' for play mode",
            ));
        }

        let root = project_root.join(".acacia").join("play-user-data");
        app.world
            .insert_resource(acacia_asset::PersistenceManager::filesystem(
                root,
                manifest.persistence.max_save_slots,
            ));
        Ok(())
    }

    /// Load and attach the project's built C# scripts into `app`, wiring console
    /// log capture. Returns `Ok(Some(state))` when managed scripts loaded,
    /// `Ok(None)` when there was no managed assembly, or `Err` on failure.
    fn setup_scripting(
        app: &mut App,
        scripts_dir: &Path,
    ) -> Result<Option<ScriptingState>, String> {
        // Capture C# Debug.Log output for the editor console. The collector is
        // process-global, but each play session installs its own receiver.
        let receiver = init_log_collector();
        app.world.insert_resource(LogReceiverResource(receiver));

        match acacia_runtime::setup_managed_play(app, scripts_dir) {
            Ok(true) => Ok(Some(ScriptingState { last_log_id: 0 })),
            Ok(false) => Ok(None),
            Err(err) => Err(err.to_string()),
        }
    }

    pub fn ui_canvas_snapshots(&self) -> Result<Vec<RuntimeUiCanvasSnapshot>, PlayError> {
        #[cfg(not(feature = "editor-package-acacia-ui"))]
        {
            let _ = self.session.as_ref().ok_or(PlayError::NotActive)?;
            return Ok(Vec::new());
        }

        #[cfg(feature = "editor-package-acacia-ui")]
        {
            let session = self.session.as_ref().ok_or(PlayError::NotActive)?;
            let Some(store) = session
                .app
                .world
                .get_resource::<acacia_ui::UiDocumentStore>()
            else {
                return Ok(Vec::new());
            };
            let mut snapshots = Vec::new();
            for (entity, state) in store.iter() {
                let node_id = session.app.world.get_entity_id(*entity).ok_or_else(|| {
                    PlayError::backend(format!(
                        "live UICanvas entity {entity:?} has no node id for Game View mirroring"
                    ))
                })?;
                snapshots.push(RuntimeUiCanvasSnapshot {
                    node_id,
                    document: acacia_ui::UIDocument {
                        dom: state.dom.clone(),
                        stylesheets: state.stylesheets.clone(),
                        css_hrefs: Vec::new(),
                    },
                });
            }
            Ok(snapshots)
        }
    }
}

impl PlayModeBackend for RuntimePlayBackend {
    fn set_viewport_size(&mut self, width: u32, height: u32) -> Result<(), PlayError> {
        let width = width.max(1);
        let height = height.max(1);
        let changed = self.viewport_width != width || self.viewport_height != height;
        self.viewport_width = width;
        self.viewport_height = height;
        self.viewport_resized_pending |= changed;
        if let Some(session) = self.session.as_mut() {
            #[cfg(feature = "editor-package-acacia-render")]
            Self::apply_viewport_size_to_world(&mut session.app.world, width, height, changed);
            #[cfg(not(feature = "editor-package-acacia-render"))]
            let _ = session;
        }
        Ok(())
    }

    fn enter(
        &mut self,
        node_file: &NodeFile,
        project_root: &Path,
    ) -> Result<PlayStepResult, PlayError> {
        if self.session.is_some() {
            return Err(PlayError::AlreadyActive);
        }

        // Scripts run only when the project has already been built (the editor's
        // BuildScripts route writes here). If the authored world contains script
        // tables, missing or broken script output is a play-mode error; running a
        // scripted world as physics-only would make script failures look valid.
        let scripts_dir = project_root.join(SCRIPTS_DIR);
        let authored_scripts = node_file.nodes.iter().any(|node| !node.scripts.is_empty());
        let want_scripts = scripts_dir.is_dir() && scripts_dir_has_runtime_config(&scripts_dir);
        if authored_scripts && !want_scripts {
            return Err(PlayError::backend(format!(
                "world contains authored scripts but compiled scripts are not available at {}; run Build Scripts before entering play",
                scripts_dir.display()
            )));
        }

        let mut app = if want_scripts {
            Self::build_scripting_app()
        } else {
            Self::build_app()
        };
        Self::apply_project_engine_packages(&mut app, project_root)?;

        // Apply the project's authored settings before the world loads, exactly as
        // a real `acacia run` does in `boot_project`: `load_all_settings` runs each
        // registered provider's `apply_to_world`, so pressing Play after editing
        // `ProjectSettings/*.acaciadata` picks the edits up at play start. This
        // publishes layer names and the per-dimension collision matrices (via
        // `LayerSettings`), input action maps (via `InputSettings` in scripted
        // PlayMode), plus `PhysicsConfig`; the physics plugins consume the
        // matrices on the next fixed tick.
        load_all_settings(&mut app.world, project_root);
        #[cfg(feature = "editor-package-acacia-audio")]
        {
            if app
                .world
                .get_resource::<acacia_audio::AudioConfig>()
                .is_some()
            {
                acacia_audio::refresh_audio_mixer_state(&mut app.world);
            }
        }
        Self::configure_play_persistence(&mut app, project_root)?;

        // Translate the editor's authoring world (components keyed by name) into
        // the canonical descriptor-id form the runtime loader expects. Keep the
        // per-node `scripts` tables when scripting is enabled so the loader can
        // turn them into pending managed-script attachments.
        let (canonical, mut logs) = {
            let registry = app
                .world
                .get_resource::<NodeComponentRegistry>()
                .ok_or_else(|| PlayError::backend("node component registry is not registered"))?;
            canonicalize_world_node_file(node_file, registry, want_scripts, project_root)?
        };

        let load = load_node_file_into_world(&mut app.world, &canonical)
            .map_err(|err| PlayError::backend(format!("world load failed: {err}")))?;
        hydrate_ui_documents_from_project(&mut app.world, project_root);

        #[cfg(feature = "editor-package-acacia-render")]
        {
            let (viewport_width, viewport_height) = self.viewport_size();
            Self::apply_viewport_size_to_world(
                &mut app.world,
                viewport_width,
                viewport_height,
                true,
            );
        }

        let entity_count = load.all_entities.len();
        logs.push(PlayLog::info(format!(
            "Entered play mode: loaded {entity_count} entit{}.",
            if entity_count == 1 { "y" } else { "ies" }
        )));

        let scripting = if want_scripts {
            match Self::setup_scripting(&mut app, &scripts_dir) {
                Ok(Some(state)) => {
                    logs.push(PlayLog::info("Loaded C# scripts for play."));
                    Some(state)
                }
                Ok(None) => {
                    return Err(PlayError::backend(format!(
                        "world contains authored scripts but no managed assembly was loaded from {}",
                        scripts_dir.display()
                    )));
                }
                Err(err) => {
                    return Err(PlayError::backend(format!("C# scripts not loaded: {err}")))
                }
            }
        } else {
            None
        };

        self.session = Some(PlaySession {
            app,
            node_id: load.node_id,
            node_name: load.node_name,
            entities: load.all_entities,
            #[cfg(feature = "editor-package-acacia-input")]
            pending_input: PendingPlayInput::default(),
            frame: 0,
            scripting,
        });

        // Surface any C# logs emitted during attach (Awake/OnEnable run there).
        if let Some(session) = self.session.as_mut() {
            logs.extend(drain_session_logs(session));
        }
        Ok(PlayStepResult { frame: 0, logs })
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        for _ in 0..frames {
            #[cfg(feature = "editor-package-acacia-render")]
            let (viewport_width, viewport_height) = self.viewport_size();
            #[cfg(feature = "editor-package-acacia-render")]
            let resized = std::mem::take(&mut self.viewport_resized_pending);
            let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
            #[cfg(feature = "editor-package-acacia-render")]
            Self::apply_viewport_size_to_world(
                &mut session.app.world,
                viewport_width,
                viewport_height,
                resized,
            );
            #[cfg(feature = "editor-package-acacia-input")]
            if let Some(input) = session.app.world.get_resource_mut::<InputResource>() {
                session.pending_input.apply_to(input);
            }
            // Stamp the frame number so captured logs carry it, then tick.
            if session.scripting.is_some() {
                set_current_frame(session.frame + 1);
            }
            let frame_no = session.frame + 1;
            // Guard the tick: a panicking script must not abort the editor.
            if let Err(panic) = session.app.update_guarded() {
                // Tear the session down so `is_active()` becomes false and the
                // host stops driving a world left mid-unwind, then surface the
                // panic text to the caller (the host turns it into a non-crashing
                // error response).
                self.session = None;
                return Err(PlayError::backend(format!(
                    "script panic on frame {frame_no}: {}",
                    panic.message
                )));
            }
            session.frame += 1;
            #[cfg(feature = "editor-package-acacia-render")]
            Self::clear_window_resize_flag(&mut session.app.world);
        }
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        let logs = drain_session_logs(session);
        Ok(PlayStepResult {
            frame: session.frame,
            logs,
        })
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        if let Some(session) = self.session.as_mut() {
            if session.scripting.is_some() {
                acacia_runtime::teardown_managed_play(&mut session.app.world).map_err(|err| {
                    PlayError::backend(format!("managed play teardown failed: {err}"))
                })?;
            }
        }
        self.session = None;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        let session = self.session.as_ref().ok_or(PlayError::NotActive)?;
        save_world_node(
            &session.app.world,
            session.node_id,
            &session.node_name,
            &session.entities,
        )
        .map_err(|err| PlayError::backend(format!("world snapshot failed: {err}")))
    }

    fn apply_node(&mut self, node: &NodeData) -> Result<(), PlayError> {
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        apply_node_to_live_world(&mut session.app.world, node)
    }

    fn reload_scripts(&mut self, _project_root: &Path) -> Result<ScriptReloadResult, PlayError> {
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        if session.scripting.is_none() {
            return Err(PlayError::backend(
                "no managed scripts are running in this play session",
            ));
        }

        let snapshot_entities = reload_snapshot_entities(&session.app.world, &session.entities);
        let live_script_count = count_live_managed_script_slots(&session.app.world);
        let snapshot = save_world_node(
            &session.app.world,
            session.node_id,
            &session.node_name,
            &snapshot_entities,
        )
        .map_err(|err| PlayError::backend(format!("script reload snapshot failed: {err}")))?;
        let staged = stage_reload_pending_script_fields(&mut session.app.world, &snapshot)?;
        if live_script_count > 0 && staged == 0 {
            return Err(PlayError::backend(
                "script reload found live script instances but no audited script field snapshot",
            ));
        }

        let report = acacia_runtime::reload_managed_play(&mut session.app.world)
            .map_err(|err| PlayError::backend(format!("script reload failed: {err}")))?;
        if report.detached_scripts > 0 && report.reattached_scripts != staged {
            return Err(PlayError::backend(format!(
                "script reload reattached {}/{} staged scripts after detaching {} live scripts",
                report.reattached_scripts, staged, report.detached_scripts
            )));
        }
        session.entities = snapshot_entities;

        let message = if report.patch_requested_without_deltas {
            format!(
                "Patch reload was requested, but Build Scripts produced no metadata/IL deltas; ran an explicit full reload and reattached {} script(s).",
                report.reattached_scripts
            )
        } else {
            format!(
                "Full script reload completed; reattached {} script(s).",
                report.reattached_scripts
            )
        };

        Ok(ScriptReloadResult {
            mode: match report.mode {
                acacia_runtime::ManagedPlayScriptReloadMode::Patch => ScriptReloadMode::Patch,
                acacia_runtime::ManagedPlayScriptReloadMode::Full => ScriptReloadMode::Full,
            },
            message,
        })
    }

    fn send_command(&mut self, script: &str, field: &str, value: &str) -> Result<(), PlayError> {
        let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
        if session.scripting.is_none() {
            return Err(PlayError::backend(
                "no managed scripts are running in this play session",
            ));
        }
        // Copy the entity list first so the mutable world borrow below does not
        // conflict with reading `session.entities`.
        let entities = session.entities.clone();
        let world = &mut session.app.world;

        // Resolve the script's type id and the target field's encoding metadata
        // from the loaded field map (keyed by the script class name).
        let (type_id, entry) = {
            let field_map = world.get_resource::<FieldMapResource>().ok_or_else(|| {
                PlayError::backend("script field map is not loaded; was the project built?")
            })?;
            let blob = field_map
                .get_by_name(script)
                .ok_or_else(|| PlayError::backend(format!("unknown script type '{script}'")))?;
            let entry = blob
                .dynamic_fields
                .iter()
                .find(|dynamic| dynamic.name == field)
                .cloned()
                .ok_or_else(|| {
                    PlayError::backend(format!(
                        "script '{script}' has no string field '{field}' to receive a command"
                    ))
                })?;
            (blob.type_id, entry)
        };

        // Encode the command into the managed dynamic-field binary format (the
        // same path world-load hydration uses), so the next step's sync-from-ECS
        // delivers it to the running C# instance verbatim.
        let bytes = dynamic_toml_to_binary(&toml::Value::String(value.to_owned()), &entry)
            .ok_or_else(|| PlayError::backend("failed to encode command value"))?;

        // Find the live entity carrying this script.
        let component_id = world
            .get_resource::<ScriptTypeMap>()
            .and_then(|map| map.component_id(ScriptTypeId(type_id)))
            .ok_or_else(|| PlayError::backend("script type is not registered in the world"))?;
        let target = entities
            .into_iter()
            .find(|&entity| world.has_component_by_id(entity, component_id))
            .ok_or_else(|| {
                PlayError::backend(format!("no live entity is running script '{script}'"))
            })?;

        // Write the field. Attached scripts with dynamic fields already carry a
        // DynamicScriptFields component (created during hydration); guard the
        // empty case anyway so we never clobber existing dynamic fields.
        if world.get_component::<DynamicScriptFields>(target).is_none() {
            world.add_component(target, DynamicScriptFields::default());
        }
        world
            .get_component_mut::<DynamicScriptFields>(target)
            .expect("DynamicScriptFields present after ensure")
            .set(type_id, field.to_owned(), DynamicFieldValue::binary(bytes));

        Ok(())
    }

    fn send_input(&mut self, keys: &[String]) -> Result<(), PlayError> {
        #[cfg(not(feature = "editor-package-acacia-input"))]
        {
            let _ = keys;
            let _ = self.session.as_mut().ok_or(PlayError::NotActive)?;
            return Err(PlayError::backend(
                "input injection is not available in this editor build profile",
            ));
        }

        #[cfg(feature = "editor-package-acacia-input")]
        {
            let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
            // Raw keyboard state lives in the InputResource that `build_scripting_app`
            // inserts; the physics-only tier has none (and runs no scripts to read it).
            session
                .app
                .world
                .get_resource::<InputResource>()
                .ok_or_else(|| {
                    PlayError::backend(
                    "this play session has no input state (only scripted sessions accept input)",
                )
                })?;
            session.pending_input.queue_keyboard_held(keys);
            Ok(())
        }
    }

    fn send_text(&mut self, text: &str) -> Result<(), PlayError> {
        #[cfg(not(feature = "editor-package-acacia-input"))]
        {
            let _ = text;
            let _ = self.session.as_mut().ok_or(PlayError::NotActive)?;
            return Err(PlayError::backend(
                "text input injection is not available in this editor build profile",
            ));
        }

        #[cfg(feature = "editor-package-acacia-input")]
        {
            let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
            session
            .app
            .world
            .get_resource::<InputResource>()
            .ok_or_else(|| {
                PlayError::backend(
                    "this play session has no input state (only scripted sessions accept text input)",
                )
        })?;
            session.pending_input.queue_keyboard_text(text);
            Ok(())
        }
    }

    fn send_pointer(&mut self, x: f32, y: f32, buttons: &[String]) -> Result<(), PlayError> {
        #[cfg(not(feature = "editor-package-acacia-input"))]
        {
            let _ = (x, y, buttons);
            let _ = self.session.as_mut().ok_or(PlayError::NotActive)?;
            return Err(PlayError::backend(
                "pointer injection is not available in this editor build profile",
            ));
        }

        #[cfg(feature = "editor-package-acacia-input")]
        {
            let session = self.session.as_mut().ok_or(PlayError::NotActive)?;
            for button in buttons {
                canonical_mouse_button_name(button)?;
            }
            // Raw mouse state lives in the same InputResource as the keyboard; the
            // physics-only tier has none (and runs no scripts to read it).
            session
                .app
                .world
                .get_resource::<InputResource>()
                .ok_or_else(|| {
                    PlayError::backend(
                    "this play session has no input state (only scripted sessions accept input)",
                )
                })?;
            session.pending_input.queue_pointer_held([x, y], buttons);
            Ok(())
        }
    }

    fn render_frame(
        &mut self,
        node_file: &NodeFile,
        project_root: &Path,
        width: u32,
        height: u32,
        output: &Path,
    ) -> Result<RenderedFrame, PlayError> {
        #[cfg(not(feature = "editor-package-acacia-render"))]
        {
            let _ = (node_file, project_root, width, height, output);
            return Err(PlayError::backend(
                "headless rendering is not available in this editor build profile",
            ));
        }

        #[cfg(feature = "editor-package-acacia-render")]
        {
            let width = width.max(1);
            let height = height.max(1);

            let mut app = Self::build_render_app();

            // Translate authoring components into canonical descriptor form, then
            // load into the live world. Scripts are dropped: a screenshot renders
            // geometry as authored, not behavior. The world's own camera (if any)
            // drives the view and clear color; with no camera the graph still does a
            // default clear pass.
            let (canonical, _logs) = {
                let registry = app
                    .world
                    .get_resource::<NodeComponentRegistry>()
                    .ok_or_else(|| {
                        PlayError::backend("node component registry is not registered")
                    })?;
                canonicalize_world_node_file(node_file, registry, false, project_root)?
            };
            load_node_file_into_world(&mut app.world, &canonical)
                .map_err(|err| PlayError::backend(format!("world load failed: {err}")))?;
            hydrate_ui_documents_from_project(&mut app.world, project_root);
            Self::apply_viewport_size_to_world(&mut app.world, width, height, true);

            // Editor preview: stand in a placeholder cube for any mesh that has not
            // been imported yet, so a screenshot shows world structure rather than an
            // empty frame.
            inject_placeholder_geometry(&mut app.world);

            // No GPU adapter (e.g. headless CI without a device) -> cannot render.
            if app.world.get_resource::<GpuDevice>().is_none() {
                return Err(PlayError::backend(
                    "no GPU adapter is available for offscreen rendering",
                ));
            }

            // Allocate an offscreen render target with COPY_SRC for readback. The
            // descriptor borrows GpuDevice + TextureStore, so remove/reinsert them
            // around the call (mirrors the render pipeline's own pattern).
            let target = {
                let gpu = app
                    .world
                    .remove_resource::<GpuDevice>()
                    .expect("GpuDevice present");
                let mut textures = app
                    .world
                    .remove_resource::<TextureStore>()
                    .ok_or_else(|| PlayError::backend("texture store is missing"))?;
                let target = FrameTargetDescriptor::editor_viewport(width, height)
                    .with_debug_readback()
                    .create(&gpu, &mut textures);
                app.world.insert_resource(gpu);
                app.world.insert_resource(textures);
                target
            };

            // The render pipeline consumes FrameTarget as a world resource.
            app.world.insert_resource(target.clone());
            app.update();

            let gpu = app
                .world
                .get_resource::<GpuDevice>()
                .expect("GpuDevice present after render");
            let textures = app
                .world
                .get_resource::<TextureStore>()
                .expect("TextureStore present after render");
            let texture = textures.texture(target.texture).map_err(|err| {
                PlayError::backend(format!("render target texture missing: {err}"))
            })?;
            let pixels = read_texture_rgba8(gpu, texture, width, height);

            let (non_blank, mean_luma) = summarize_pixels(&pixels);

            let image = image::RgbaImage::from_raw(width, height, pixels)
                .ok_or_else(|| PlayError::backend("rendered pixel buffer size mismatch"))?;
            image
                .save(output)
                .map_err(|err| PlayError::backend(format!("failed to write image: {err}")))?;

            Ok(RenderedFrame {
                path: output.to_path_buf(),
                width,
                height,
                non_blank,
                mean_luma,
            })
        }
    }

    fn bake_navmesh(
        &mut self,
        vertices: &[f32],
        indices: &[u32],
        params: &NavBakeParams,
    ) -> Result<NavBakeReport, PlayError> {
        #[cfg(any(
            feature = "editor-package-acacia-navigation2d",
            feature = "editor-package-acacia-navigation3d"
        ))]
        {
            use acacia_navigation::agent_type::AgentType;
            use acacia_navigation::bake::{BakeSurface, NavMeshBakeSettings, NavMeshBuilder};
            use glam::Vec3;

            if vertices.is_empty() || indices.is_empty() {
                return Err(PlayError::backend(
                    "navmesh bake requires non-empty vertices and indices",
                ));
            }
            if vertices.len() % 3 != 0 {
                return Err(PlayError::backend(
                    "navmesh bake 'vertices' length must be a multiple of 3 (flat x,y,z triples)",
                ));
            }
            if indices.len() % 3 != 0 {
                return Err(PlayError::backend(
                    "navmesh bake 'indices' length must be a multiple of 3 (triangles)",
                ));
            }
            let positions: Vec<Vec3> = vertices
                .chunks_exact(3)
                .map(|c| Vec3::new(c[0], c[1], c[2]))
                .collect();
            let vertex_count = positions.len() as u32;
            if let Some(bad) = indices.iter().copied().find(|&i| i >= vertex_count) {
                return Err(PlayError::backend(format!(
                    "navmesh bake index {bad} is out of range for {vertex_count} vertices"
                )));
            }

            let agent = AgentType {
                radius: params.agent_radius.unwrap_or(AgentType::default().radius),
                height: params.agent_height.unwrap_or(AgentType::default().height),
                step_height: params
                    .agent_step_height
                    .unwrap_or(AgentType::default().step_height),
                max_slope: params
                    .agent_max_slope_degrees
                    .map(f32::to_radians)
                    .unwrap_or(AgentType::default().max_slope),
                ..AgentType::default()
            };
            let mut settings = NavMeshBakeSettings::default();
            if let Some(cell_size) = params.cell_size {
                settings.cell_size = cell_size;
            }
            if let Some(cell_height) = params.cell_height {
                settings.cell_height = cell_height;
            }
            if let Some(two_sided) = params.two_sided_surfaces {
                settings.two_sided_surfaces = two_sided;
            }

            let mut builder = NavMeshBuilder::new();
            builder.add_surface(BakeSurface {
                vertices: positions,
                indices: indices.to_vec(),
                area_override: None,
            });
            let navmesh = builder
                .bake(&agent, &settings)
                .map_err(|err| PlayError::backend(format!("navmesh bake failed: {err}")))?;

            let (min, max) = navmesh.bounds();
            Ok(NavBakeReport {
                polygon_count: navmesh.polygons().len(),
                vertex_count: navmesh.vertices().len(),
                bounds_min: [min.x, min.y, min.z],
                bounds_max: [max.x, max.y, max.z],
            })
        }
        #[cfg(not(any(
            feature = "editor-package-acacia-navigation2d",
            feature = "editor-package-acacia-navigation3d"
        )))]
        {
            let _ = (vertices, indices, params);
            Err(PlayError::backend(
                "navmesh baking is not available in this editor build profile",
            ))
        }
    }

    fn is_active(&self) -> bool {
        self.session.is_some()
    }

    fn scripts_loaded(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| session.scripting.is_some())
    }
}

fn reload_snapshot_entities(world: &World, session_entities: &[Entity]) -> Vec<Entity> {
    let mut entities = session_entities.to_vec();
    for entity in world.all_entities() {
        if world.get_entity_id(entity).is_some() && !entities.contains(&entity) {
            entities.push(entity);
        }
    }
    entities
}

fn count_live_managed_script_slots(world: &World) -> usize {
    let Some(script_types) = world.get_resource::<ScriptTypeMap>() else {
        return 0;
    };
    script_types
        .iter_script_components()
        .map(|(component_id, _)| world.iter_component_by_id(*component_id).count())
        .sum()
}

fn stage_reload_pending_script_fields(
    world: &mut World,
    snapshot: &NodeFile,
) -> Result<usize, PlayError> {
    let mut staged = 0usize;
    for node in &snapshot.nodes {
        if node.scripts.is_empty() {
            continue;
        }
        let Some(entity) = world.lookup_by_id(node.id) else {
            continue;
        };

        let mut pending = PendingScriptFields::default();
        for (script_name, value) in &node.scripts {
            let bytes = if let Some(script_table) = value.as_table() {
                if !script_table_enabled(script_table) {
                    continue;
                }
                toml::to_string(&script_fields_without_metadata(script_table))
                    .map_err(|err| {
                        PlayError::backend(format!(
                            "failed to serialize reload fields for script '{script_name}': {err}"
                        ))
                    })?
                    .into_bytes()
            } else {
                toml::to_string(value)
                    .map_err(|err| {
                        PlayError::backend(format!(
                            "failed to serialize reload value for script '{script_name}': {err}"
                        ))
                    })?
                    .into_bytes()
            };
            pending.scripts.insert(script_name.clone(), bytes);
            staged += 1;
        }

        if pending.scripts.is_empty() {
            continue;
        }
        world.register_component::<PendingScriptFields>("PendingScriptFields");
        if let Some(existing) = world.get_component_mut::<PendingScriptFields>(entity) {
            for (script_name, bytes) in pending.scripts {
                existing.scripts.insert(script_name, bytes);
            }
        } else {
            world.add_component(entity, pending);
        }
    }
    Ok(staged)
}

/// Cheap content summary of a tightly packed RGBA8 buffer: whether any pixel
/// differs from the first (so the frame is more than a flat clear color) and the
/// mean luminance in `0.0..=1.0`.
#[cfg(feature = "editor-package-acacia-render")]
fn summarize_pixels(pixels: &[u8]) -> (bool, f32) {
    if pixels.len() < 4 {
        return (false, 0.0);
    }
    let first = &pixels[0..3];
    let mut non_blank = false;
    let mut luma_sum = 0.0f64;
    let mut count = 0u64;
    for px in pixels.chunks_exact(4) {
        if &px[0..3] != first {
            non_blank = true;
        }
        luma_sum += 0.2126 * px[0] as f64 + 0.7152 * px[1] as f64 + 0.0722 * px[2] as f64;
        count += 1;
    }
    let mean = if count > 0 {
        (luma_sum / count as f64) / 255.0
    } else {
        0.0
    };
    (non_blank, mean as f32)
}

fn apply_node_to_live_world(world: &mut World, node: &NodeData) -> Result<(), PlayError> {
    let entity = world
        .lookup_by_id(node.id)
        .ok_or_else(|| PlayError::backend(format!("node '{}' is not loaded in play", node.id)))?;

    if node.components.contains_key("Disabled") {
        return Err(PlayError::backend(
            "component 'Disabled' is not canonical; use 'acacia.core.Disabled'",
        ));
    }

    let active = !node.components.contains_key("acacia.core.Disabled");
    world.set_active(entity, active);

    if let Some(transform) = &node.transform_3d {
        world.add_component(
            entity,
            LocalTransform3D {
                position: Vec3::from_array(transform.position),
                rotation: Quat::from_array(transform.rotation).normalize(),
                scale: Vec3::from_array(transform.scale),
            },
        );
    }
    if let Some(transform) = &node.transform_2d {
        world.add_component(
            entity,
            LocalTransform2D {
                position: Vec2::from_array(transform.position),
                rotation: transform.rotation,
                scale: Vec2::from_array(transform.scale),
            },
        );
    }

    let updates = {
        let registry = world
            .get_resource::<NodeComponentRegistry>()
            .ok_or_else(|| PlayError::backend("node component registry is not registered"))?;
        let mut updates = Vec::new();
        for (name, value) in &node.components {
            if name == "acacia.core.Disabled" {
                continue;
            }
            if let Some((descriptor, value)) = live_component_update(registry, name, value)? {
                updates.push((
                    descriptor.name.to_string(),
                    descriptor.deserialize_fn.clone(),
                    value,
                ));
            }
        }
        updates
    };

    for (name, deserialize, value) in updates {
        deserialize(world, entity, &value)
            .map_err(|err| PlayError::backend(format!("failed to apply {name}: {err}")))?;
    }

    apply_script_dynamic_fields(world, entity, node)?;

    world.propagate_active_hierarchy();
    world.propagate_transforms_3d();
    world.propagate_transforms_2d();
    Ok(())
}

fn apply_script_dynamic_fields(
    world: &mut World,
    entity: Entity,
    node: &NodeData,
) -> Result<(), PlayError> {
    if node.scripts.is_empty() {
        return Ok(());
    }
    let updates = {
        let Some(field_map) = world.get_resource::<FieldMapResource>() else {
            return Ok(());
        };
        let Some(script_types) = world.get_resource::<ScriptTypeMap>() else {
            return Ok(());
        };
        let mut updates = Vec::new();
        for (script_name, value) in &node.scripts {
            let Some(script_table) = value.as_table() else {
                continue;
            };
            if !script_table_enabled(script_table) {
                continue;
            }
            let Some(entry) = field_map.get_by_name(script_name) else {
                continue;
            };
            let type_id = ScriptTypeId(entry.type_id);
            let Some(component_id) = script_types.component_id(type_id) else {
                continue;
            };
            if !world.has_component_by_id(entity, component_id) {
                continue;
            }
            let fields = script_fields_without_metadata(script_table);
            for dynamic in &entry.dynamic_fields {
                let Some(value) = fields.get(&dynamic.name) else {
                    continue;
                };
                let bytes = dynamic_toml_to_binary(value, dynamic).ok_or_else(|| {
                    PlayError::backend(format!(
                        "failed to encode dynamic script field '{}.{}'",
                        script_name, dynamic.name
                    ))
                })?;
                updates.push((entry.type_id, dynamic.name.clone(), bytes));
            }
        }
        updates
    };
    if updates.is_empty() {
        return Ok(());
    }
    if world.get_component::<DynamicScriptFields>(entity).is_none() {
        world.add_component(entity, DynamicScriptFields::default());
    }
    let fields = world
        .get_component_mut::<DynamicScriptFields>(entity)
        .expect("DynamicScriptFields present after ensure");
    for (type_id, field, bytes) in updates {
        fields.set(type_id, field, DynamicFieldValue::binary(bytes));
    }
    Ok(())
}

fn live_component_update<'a>(
    registry: &'a NodeComponentRegistry,
    name: &str,
    value: &toml::Value,
) -> Result<Option<(&'a NodeComponentDescriptor, toml::Value)>, PlayError> {
    if let Some(descriptor) = registry.get_by_name(name).or_else(|| {
        DescriptorKey::new(name.to_string())
            .ok()
            .and_then(|key| registry.get_by_descriptor_key(&key))
    }) {
        return Ok(Some((descriptor, value.clone())));
    }
    if name.parse::<DescriptorId>().is_err() {
        return Ok(None);
    }
    let payload = try_decode_component_payload(name, value).map_err(|message| {
        PlayError::backend(format!("invalid component payload {name}: {message}"))
    })?;
    let Some(descriptor) = registry.get_by_descriptor_id(payload.descriptor_id) else {
        return Ok(None);
    };
    let fields = decode_component_fields(&descriptor.component_descriptor, &payload.fields)
        .map_err(|message| {
            PlayError::backend(format!(
                "invalid component fields for '{}': {message}",
                descriptor.name
            ))
        })?;
    Ok(Some((descriptor, toml::Value::Table(fields))))
}

/// Rewrite an authoring [`NodeFile`] so its component tables are keyed by
/// descriptor id (the canonical form `load_node_file_into_world` consumes).
///
/// The editor stores components keyed by type name with plain field tables;
/// the runtime stores them keyed by descriptor id with an encoded payload. For
/// each named component we look up its descriptor in the live registry and
/// re-encode. Components whose key already parses as a descriptor id are passed
/// through (the world is already canonical). Unknown component names — those
/// whose plugin is not loaded in this play tier — are dropped with a warning
/// rather than failing the whole load.
///
/// `keep_scripts` controls the per-node `scripts` table: when `true` (managed
/// scripting is enabled) the tables are preserved so the loader can produce
/// pending managed-script attachments; when `false` they are dropped with a
/// warning since this tier cannot run C#.
fn canonicalize_world_node_file(
    node_file: &NodeFile,
    registry: &NodeComponentRegistry,
    keep_scripts: bool,
    project_root: &Path,
) -> Result<(NodeFile, Vec<PlayLog>), PlayError> {
    let mut logs = Vec::new();
    let (mut out, instance_metas) = expand_project_node_instances(node_file.clone(), project_root)
        .map_err(|err| PlayError::backend(format!("node instance expansion failed: {err}")))?;
    for meta in instance_metas {
        for warning in meta.warnings {
            logs.push(PlayLog::new(PlayLogLevel::Warn, warning, "play"));
        }
    }
    for node in &mut out.nodes {
        let mut canonical = toml::Table::new();
        for (name, value) in node.components.iter() {
            if name.parse::<DescriptorId>().is_ok() {
                canonical.insert(name.clone(), value.clone());
                continue;
            }
            let descriptor = registry.get_by_name(name).or_else(|| {
                DescriptorKey::new(name.clone())
                    .ok()
                    .and_then(|key| registry.get_by_descriptor_key(&key))
            });
            match descriptor {
                Some(descriptor) => {
                    match encode_component_payload(&descriptor.component_descriptor, value.clone())
                    {
                        Ok(payload) => {
                            canonical
                                .insert(component_storage_key(descriptor.descriptor.id), payload);
                        }
                        Err(err) => logs.push(PlayLog::new(
                            PlayLogLevel::Warn,
                            format!("Skipped component '{name}' on '{}': {err}", node.name),
                            "play",
                        )),
                    }
                }
                None => logs.push(PlayLog::new(
                    PlayLogLevel::Warn,
                    format!(
                        "Skipped component '{name}' on '{}': no runtime descriptor registered.",
                        node.name
                    ),
                    "play",
                )),
            }
        }
        node.components = canonical;

        if !keep_scripts && !node.scripts.is_empty() {
            logs.push(PlayLog::new(
                PlayLogLevel::Warn,
                format!(
                    "Scripts on '{}' are not executed in this preview.",
                    node.name
                ),
                "play",
            ));
            node.scripts = toml::Table::new();
        }
    }
    Ok((out, logs))
}

#[cfg(feature = "editor-package-acacia-ui")]
fn hydrate_ui_documents_from_project(world: &mut World, project_root: &Path) -> usize {
    let pending: std::collections::HashSet<AssetId> = world
        .iter_all_instances::<acacia_ui::UICanvas>()
        .iter()
        .filter_map(|(_entity, canvas)| {
            let id = canvas.document.id();
            if id == AssetId::NIL || canvas.document.get().is_some() {
                None
            } else {
                Some(id)
            }
        })
        .collect();

    if pending.is_empty() {
        return 0;
    }

    let loader = acacia_ui::UIDocumentLoader;
    let mut loaded = 0;
    for asset_id in pending {
        let Some(bytes) = read_html_source_from_registry(project_root, asset_id) else {
            continue;
        };
        let mut ctx = LoadContext::new(asset_id);
        let document = match loader.load(&bytes, &mut ctx) {
            Ok(document) => document,
            Err(_) => continue,
        };
        let Some(assets) = world.get_resource_mut::<acacia_ui::UiDocumentAssets>() else {
            continue;
        };
        assets.insert(asset_id, document);
        loaded += 1;
    }
    loaded
}

#[cfg(not(feature = "editor-package-acacia-ui"))]
fn hydrate_ui_documents_from_project(_world: &mut World, _project_root: &Path) -> usize {
    0
}

#[cfg(feature = "editor-package-acacia-ui")]
fn read_html_source_from_registry(project_root: &Path, id: AssetId) -> Option<Vec<u8>> {
    let registry_text = std::fs::read_to_string(project_root.join("assets.registry")).ok()?;
    let registry = acacia_asset::AssetRegistry::from_toml(&registry_text).ok()?;
    let entry = registry.lookup(id)?;
    let ext = Path::new(&entry.path)
        .extension()
        .and_then(|value| value.to_str())?;
    if ext != "html" {
        return None;
    }
    let source = entry
        .key
        .as_ref()
        .filter(|key| key.scheme() == "project")
        .map(|key| project_root.join(key.path_without_scheme()))
        .unwrap_or_else(|| project_root.join(&entry.path));
    std::fs::read(source).ok()
}

/// Give every unresolved mesh renderer a placeholder cube and default material
/// so offscreen editor screenshots show world structure instead of an empty
/// frame. Renderers whose mesh and material already resolve are left untouched.
#[cfg(feature = "editor-package-acacia-render")]
fn inject_placeholder_geometry(world: &mut World) {
    let placeholder = Handle::<Mesh>::new(AssetId::new());
    placeholder.set_loading();
    placeholder.set_loaded(cube_mesh());

    let renderers: Vec<(Entity, MaterialId)> = world
        .iter_all_instances::<MeshRenderer>()
        .iter()
        .map(|(entity, renderer)| (*entity, renderer.material))
        .collect();

    for (entity, material) in renderers {
        let needs_mesh = world
            .get_component::<MeshFilter>(entity)
            .map(|filter| filter.mesh.get().is_none())
            .unwrap_or(true);
        if needs_mesh {
            world.add_component(
                entity,
                MeshFilter {
                    mesh: placeholder.clone(),
                    lod_meshes: Vec::new(),
                },
            );
        }

        let has_material = world
            .get_resource::<MaterialStore>()
            .is_some_and(|store| store.contains(material));
        if !has_material {
            if let Some(store) = world.get_resource_mut::<MaterialStore>() {
                store.insert(
                    material,
                    UnlitMaterial {
                        base_color: [0.85, 0.45, 0.25, 1.0],
                        ..Default::default()
                    },
                );
            }
        }
    }
}

/// True when `dir` contains a CoreCLR `*.runtimeconfig.json`, i.e. a built
/// managed script assembly is present to load.
fn scripts_dir_has_runtime_config(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries.flatten().any(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.ends_with(".runtimeconfig.json"))
            })
        })
        .unwrap_or(false)
}

/// Drain newly produced console entries (including C# `Debug.Log`) from a
/// scripting session and convert them to [`PlayLog`]s for the editor console.
/// Returns empty for physics-only sessions.
fn drain_session_logs(session: &mut PlaySession) -> Vec<PlayLog> {
    if session.scripting.is_none() {
        return Vec::new();
    }
    let last_id = session.scripting.as_ref().unwrap().last_log_id;
    let mut max_id = last_id;
    let mut out = Vec::new();
    if let Some(store) = session.app.world.get_resource::<LogStoreResource>() {
        for entry in store.0.entries_since(last_id) {
            max_id = max_id.max(entry.id);
            out.push(PlayLog::new(
                map_log_level(entry.level),
                entry.message.to_string(),
                log_source_label(&entry.source),
            ));
        }
    }
    session.scripting.as_mut().unwrap().last_log_id = max_id;
    out
}

fn map_log_level(level: LogLevel) -> PlayLogLevel {
    match level {
        LogLevel::Warning => PlayLogLevel::Warn,
        LogLevel::Error | LogLevel::Assert => PlayLogLevel::Error,
        LogLevel::Verbose | LogLevel::Log => PlayLogLevel::Info,
    }
}

fn log_source_label(source: &LogSource) -> String {
    match source {
        LogSource::CSharp { file, line } => format!("csharp:{file}:{line}"),
        LogSource::Rust { module, .. } => format!("rust:{module}"),
        LogSource::Engine => "engine".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::LocalTransform3D;
    use acacia_node::create_node;
    use acacia_physics::{Collider, Rigidbody3D};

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
    fn pending_play_input_preserves_click_edges_until_frame_apply() {
        let mut input = InputResource::new();
        let mut pending = PendingPlayInput::default();

        pending.queue_pointer_held([10.0, 20.0], &["LeftButton".to_string()]);
        pending.queue_pointer_held([10.0, 20.0], &[]);

        assert_eq!(
            pending.pending_event_count(),
            3,
            "position, down edge, and deferred up edge must all remain queued"
        );

        pending.apply_to(&mut input);
        let left = ControlId(input.interner.lookup("Mouse/LeftButton").unwrap());

        assert_eq!(input.raw_state.mouse.position, [10.0, 20.0]);
        assert!(
            input.raw_state.mouse.is_down(left),
            "quick click still exposes down edge"
        );
        assert!(
            input.raw_state.mouse.is_held(left),
            "quick click keeps a pressed frame before release"
        );
        assert!(
            !input.raw_state.mouse.is_up(left),
            "quick click release must not collapse into the down frame"
        );
        assert_eq!(pending.pending_event_count(), 1);

        pending.apply_to(&mut input);
        assert!(
            input.raw_state.mouse.is_up(left),
            "quick click exposes release on the following frame"
        );
        assert!(
            !input.raw_state.mouse.is_held(left),
            "quick click is not held after release"
        );
        assert_eq!(pending.pending_event_count(), 0);
    }

    #[test]
    fn pending_play_input_holds_keyboard_without_repeating_edges() {
        let mut input = InputResource::new();
        let mut pending = PendingPlayInput::default();

        pending.queue_keyboard_held(&["W".to_string()]);
        pending.apply_to(&mut input);
        let w = ControlId(input.interner.lookup("Keyboard/W").unwrap());
        assert!(input.raw_state.keyboard.is_down(w));
        assert!(input.raw_state.keyboard.is_held(w));

        pending.apply_to(&mut input);
        assert!(
            !input.raw_state.keyboard.is_down(w),
            "held key must not repeat down edge without a new key transition"
        );
        assert!(input.raw_state.keyboard.is_held(w));

        pending.queue_keyboard_held(&[]);
        pending.apply_to(&mut input);
        assert!(input.raw_state.keyboard.is_up(w));
        assert!(!input.raw_state.keyboard.is_held(w));
    }

    #[test]
    fn pending_play_input_splits_fast_keyboard_tap_across_frames() {
        let mut input = InputResource::new();
        let mut pending = PendingPlayInput::default();

        pending.queue_keyboard_held(&["Space".to_string()]);
        pending.queue_keyboard_held(&[]);
        pending.apply_to(&mut input);
        let space = ControlId(input.interner.lookup("Keyboard/Space").unwrap());

        assert!(input.raw_state.keyboard.is_down(space));
        assert!(input.raw_state.keyboard.is_held(space));
        assert!(!input.raw_state.keyboard.is_up(space));
        assert_eq!(pending.pending_event_count(), 1);

        pending.apply_to(&mut input);
        assert!(input.raw_state.keyboard.is_up(space));
        assert!(!input.raw_state.keyboard.is_held(space));
        assert_eq!(pending.pending_event_count(), 0);
    }

    #[test]
    fn pending_play_input_applies_text_for_one_frame() {
        let mut input = InputResource::new();
        let mut pending = PendingPlayInput::default();

        pending.queue_keyboard_text("Hero");
        pending.apply_to(&mut input);
        assert_eq!(input.raw_state.keyboard.text_this_frame(), "Hero");
        assert_eq!(pending.pending_event_count(), 0);

        pending.apply_to(&mut input);
        assert_eq!(input.raw_state.keyboard.text_this_frame(), "");
    }

    #[test]
    fn mouse_button_validation_requires_canonical_names() {
        assert!(canonical_mouse_button_name("LeftButton").is_ok());
        assert!(canonical_mouse_button_name("RightButton").is_ok());
        assert!(canonical_mouse_button_name("leftButton").is_err());
        assert!(canonical_mouse_button_name("Left").is_err());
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

        inject_placeholder_geometry(&mut app.world);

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
