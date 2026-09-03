//! Which play child an editor drives, and what play mode is without one.
//!
//! Play mode runs in a separate process, and a separate process can be missing:
//! an editor built without its child, or one pointed at a path where no child
//! is. Neither is a reason for the editor not to open -- authoring, importing
//! and building all still work -- so the failure is not raised at startup. It is
//! installed as the play backend itself and reported by the first call that
//! wanted the child, which puts it on the path every other play failure already
//! travels: the message the Play button shows.
//!
//! It lives beside the trait because every host that drives play drives it this
//! way: the windowed shell and the headless CLI install the same backend, and
//! neither of them links an engine to do it.

use std::path::{Path, PathBuf};

use acacia_node::{NodeData, NodeFile};

use crate::ipc_backend::{IpcPlayBackend, CHILD_PATH_VAR};
use crate::{
    NavBakeParams, NavBakeReport, PlayError, PlayInputState, PlayModeBackend, PlayStepResult,
    PlayUiCanvasSnapshot, RenderedFrame, ScriptReloadResult,
};

/// The play child's file name, without the platform's executable suffix.
const CHILD_FILE_NAME: &str = "acacia-play-child";

/// An editor's play backend: the child it spawned, or why it has none.
#[derive(Debug)]
pub enum PlayChild {
    /// The proxy for a running play child, which answers every call.
    Spawned(IpcPlayBackend),
    /// No child was spawned, and this is why. Every call reports it instead.
    Unavailable(String),
}

impl PlayChild {
    /// Spawn the play child this editor drives, or remember why it could not be.
    ///
    /// The reason is logged as well as kept, so a user who never presses Play can
    /// still find out from the console that play mode would refuse, and one who
    /// does press it does not have to go looking.
    pub fn spawn() -> Self {
        match spawn_child() {
            Ok(child) => Self::Spawned(child),
            Err(error) => {
                let reason = format!("play mode is unavailable: {error}");
                tracing::error!("{reason}");
                Self::Unavailable(reason)
            }
        }
    }

    /// The proxy, for the trait's observing calls.
    fn proxy(&self) -> Result<&IpcPlayBackend, PlayError> {
        match self {
            Self::Spawned(child) => Ok(child),
            Self::Unavailable(reason) => Err(PlayError::backend(reason.clone())),
        }
    }

    /// The proxy, for the trait's calls that drive the session.
    fn proxy_mut(&mut self) -> Result<&mut IpcPlayBackend, PlayError> {
        match self {
            Self::Spawned(child) => Ok(child),
            Self::Unavailable(reason) => Err(PlayError::backend(reason.clone())),
        }
    }
}

impl PlayModeBackend for PlayChild {
    fn set_viewport_size(&mut self, width: u32, height: u32) -> Result<(), PlayError> {
        self.proxy_mut()?.set_viewport_size(width, height)
    }

    fn enter(
        &mut self,
        world: &NodeFile,
        project_root: &Path,
    ) -> Result<PlayStepResult, PlayError> {
        self.proxy_mut()?.enter(world, project_root)
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        self.proxy_mut()?.step(frames)
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        match self {
            Self::Spawned(child) => child.exit(),
            // Stopping is defined as a no-op when nothing is active, and nothing
            // can be active without a child. Refusing here would replace the
            // message that explained the refusal with one about the cleanup that
            // followed it.
            Self::Unavailable(_) => Ok(()),
        }
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.proxy()?.snapshot()
    }

    fn ui_canvas_snapshots(&self) -> Result<Vec<PlayUiCanvasSnapshot>, PlayError> {
        self.proxy()?.ui_canvas_snapshots()
    }

    fn input_state(&self) -> Result<PlayInputState, PlayError> {
        self.proxy()?.input_state()
    }

    fn send_command(&mut self, script: &str, field: &str, value: &str) -> Result<(), PlayError> {
        self.proxy_mut()?.send_command(script, field, value)
    }

    fn send_input(&mut self, keys: &[String]) -> Result<(), PlayError> {
        self.proxy_mut()?.send_input(keys)
    }

    fn send_text(&mut self, text: &str) -> Result<(), PlayError> {
        self.proxy_mut()?.send_text(text)
    }

    fn send_pointer(&mut self, x: f32, y: f32, buttons: &[String]) -> Result<(), PlayError> {
        self.proxy_mut()?.send_pointer(x, y, buttons)
    }

    fn render_frame(
        &mut self,
        world: &NodeFile,
        project_root: &Path,
        width: u32,
        height: u32,
        output: &Path,
    ) -> Result<RenderedFrame, PlayError> {
        self.proxy_mut()?
            .render_frame(world, project_root, width, height, output)
    }

    fn bake_navmesh(
        &mut self,
        vertices: &[f32],
        indices: &[u32],
        params: &NavBakeParams,
    ) -> Result<NavBakeReport, PlayError> {
        self.proxy_mut()?.bake_navmesh(vertices, indices, params)
    }

    fn apply_node(&mut self, node: &NodeData) -> Result<(), PlayError> {
        self.proxy_mut()?.apply_node(node)
    }

    fn reload_scripts(&mut self, project_root: &Path) -> Result<ScriptReloadResult, PlayError> {
        self.proxy_mut()?.reload_scripts(project_root)
    }

    fn is_active(&self) -> bool {
        // Installing a backend asks this first, so an editor with no child has to
        // be able to answer it: refusing here would refuse to install the very
        // backend that carries the reason there is no child.
        matches!(self, Self::Spawned(child) if child.is_active())
    }

    fn scripts_loaded(&self) -> bool {
        matches!(self, Self::Spawned(child) if child.scripts_loaded())
    }
}

/// Spawn the child this editor is to speak to.
///
/// A named child wins: a developer running out of a cargo target directory, and
/// every harness that builds one, names it through `ACACIA_PLAY_CHILD_PATH`, and
/// the play crate owns what a named path has to be. With nothing named, the
/// child is the one beside the editor's own executable -- where a cargo dev
/// build puts both binaries, and where an installed editor ships its child.
fn spawn_child() -> Result<IpcPlayBackend, PlayError> {
    if std::env::var_os(CHILD_PATH_VAR).is_some() {
        return IpcPlayBackend::from_env();
    }
    IpcPlayBackend::spawn(&child_beside_editor()?)
}

/// The play child next to the running editor.
///
/// The absence is reported here rather than left to the spawn, because "no such
/// file" from the operating system names neither the file that was wanted nor a
/// way to get one.
fn child_beside_editor() -> Result<PathBuf, PlayError> {
    let editor = std::env::current_exe().map_err(|error| {
        PlayError::backend(format!(
            "the editor cannot name its own executable, so it cannot find a play child beside it: \
             {error}"
        ))
    })?;
    let directory = editor.parent().ok_or_else(|| {
        PlayError::backend(format!(
            "the editor executable {} is in no directory to look for a play child in",
            editor.display()
        ))
    })?;
    let child = directory.join(format!("{CHILD_FILE_NAME}{}", std::env::consts::EXE_SUFFIX));
    if !child.is_file() {
        return Err(PlayError::backend(format!(
            "there is no play child at {}; build one with `cargo build -p acacia-play-child`, or \
             name one with {CHILD_PATH_VAR}",
            child.display()
        )));
    }
    Ok(child)
}
