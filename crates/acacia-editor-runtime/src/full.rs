//! Live-engine play backend for the headless editor.
//!
//! Implements [`acacia_editor_play::PlayModeBackend`] by owning a windowless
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
//!   timestep (`Physics3DConfig::fixed_timestep`), and with no `FixedTimestep`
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
use acacia_editor_play::PlayError;
#[cfg(test)]
use acacia_editor_play::PlayModeBackend;
#[cfg(test)]
use acacia_node::{save_world_node, NodeComponentRegistry, NodeFile};
use acacia_paths::AcaciaPaths;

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
    user_paths: Option<AcaciaPaths>,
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
            user_paths: None,
            viewport_width: DEFAULT_PLAY_VIEWPORT_WIDTH,
            viewport_height: DEFAULT_PLAY_VIEWPORT_HEIGHT,
            viewport_resized_pending: true,
        }
    }
}

impl Drop for RuntimePlayBackend {
    fn drop(&mut self) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if !acacia_runtime::managed_play_is_loaded(&session.app.world) {
            return;
        }
        let cleanup = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            acacia_runtime::abort_managed_play(&mut session.app.world)
        }));
        match cleanup {
            Ok(Ok(_)) => {}
            Ok(Err(error)) => {
                eprintln!("managed play cleanup failed while dropping the editor backend: {error}");
            }
            Err(_) => {
                eprintln!("managed play cleanup panicked while dropping the editor backend");
            }
        }
    }
}

impl RuntimePlayBackend {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_user_paths(mut self, paths: AcaciaPaths) -> Self {
        self.user_paths = Some(paths);
        self
    }

    fn resolved_user_paths(&self) -> Result<AcaciaPaths, PlayError> {
        match &self.user_paths {
            Some(paths) => Ok(paths.clone()),
            None => AcaciaPaths::discover().map_err(|err| {
                PlayError::backend(format!("failed to resolve editor user paths: {err}"))
            }),
        }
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

    fn configure_play_persistence(
        app: &mut App,
        project_root: &Path,
        user_paths: &AcaciaPaths,
    ) -> Result<(), PlayError> {
        project_config::configure_play_persistence(app, project_root, user_paths)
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
mod tests;
