//! Select the project's linked Play executable when its session starts.
//! Each entry starts a fresh process; stopping or replacing it drops and reaps
//! the old child through the IPC backend. Viewport and present settings can
//! arrive before the project is known and are applied when the child is
//! selected.

use std::path::{Path, PathBuf};
use std::time::Duration;

use acacia_asset::RuntimeRole;
use acacia_inspection::{
    InspectionReply, InspectionRequest, InspectionTransport, InspectionUnavailable, PlaySessionId,
};
use acacia_node::{NodeData, NodeFile, UnloadedComponent};
use acacia_paths::install::{InstallLayout, Tool};
use acacia_project::native_plugins::image_store::ImageLease;
use acacia_project::play_plan::InstanceView;

use crate::ipc_backend::{CHILD_PATH_VAR, IpcPlayBackend, REQUEST_TIMEOUT};
use crate::{
    LiveNodeEdit, NavBakeParams, NavBakeReport, PlayError, PlayInput, PlayInputState, PlayLaunchValue, PlayLog,
    PlayModeBackend, PlayProgress, PlayRunMode, PlaySessionStart, PlayStepResult, PlayUICanvasSnapshot, PlayViewport,
    PlayWorldDiff, PlayWorldQuery, PresentTarget, RenderedFrame, ScriptReloadResult, SharedFrameSlots,
};

/// A lazily selected child belonging to the project being played.
#[derive(Debug, Default)]
pub struct PlayChild {
    child: Option<IpcPlayBackend>,
    viewport: Option<PlayViewport>,
    /// Where the session shows its frames. A session restarted for a Rust
    /// script reload keeps it; only an exit ends it.
    present: Option<PresentTarget>,
    /// The memory of the GPU slots of a ring, which a restarted child gets
    /// again ahead of the target naming that ring.
    frame_slots: Option<SharedFrameSlots>,
    /// Whether the running game is a headless one, whose child is told none of
    /// the three above.
    headless: bool,
    project_root: Option<PathBuf>,
    /// The executable the child is running, to compare with the project's current
    /// one when scripts reload.
    executable: Option<PathBuf>,
    /// The role of the program the child is running. A child that belongs to no
    /// project is the prebuilt one, which is a client.
    role: RuntimeRole,
    /// Keeps the running image from being pruned while the child runs it.
    lease: Option<ImageLease>,
    /// The mode the host last set, so a session restarted under it -- a Rust
    /// script reload -- keeps running the way the host left it.
    run_mode: PlayRunMode,
    /// The launch values of the running game, which a session restarted for a
    /// Rust script reload is given again.
    launch_values: Vec<PlayLaunchValue>,
    /// The components the running game does not load, given again with them.
    unloaded_components: Vec<UnloadedComponent>,
    /// What a restarted session answered to its entry, until the next answer
    /// carries it to the host: a reload has no room for it in its own.
    reentered: PlayStepResult,
    /// The last lines of the children this session no longer has.
    stderr_logs: Vec<PlayLog>,
}

impl PlayChild {
    pub fn new() -> Self {
        Self::default()
    }

    fn proxy(&self) -> Result<&IpcPlayBackend, PlayError> {
        self.child.as_ref().ok_or(PlayError::NotActive)
    }

    fn proxy_mut(&mut self) -> Result<&mut IpcPlayBackend, PlayError> {
        self.child.as_mut().ok_or(PlayError::NotActive)
    }

    /// The child, unless it is lost. A lost one stays until its game is ended
    /// or the next one starts, and answers every call with how it was lost;
    /// what the host sets for its view meanwhile is for the next child.
    fn listening_child(&mut self) -> Option<&mut IpcPlayBackend> {
        self.child.as_mut().filter(|child| child.takes_requests())
    }

    /// Whether the child can draw no picture and bake nothing for the host: it
    /// is lost, or it is a server whose game is over. Only a client's program
    /// draws a picture, and the one a bake uses is a client's too.
    fn is_spent(&self) -> bool {
        self.child.as_ref().is_some_and(|child| !child.takes_requests()) || self.role.is_server() && !self.is_active()
    }

    /// Start the project's program for `role` in the place of the child there
    /// is.
    fn start_project(&mut self, project_root: &Path, role: RuntimeRole) -> Result<(), PlayError> {
        self.stop_previous_child();
        let (executable, lease) = project_executable(project_root, role)?;
        let project_root = project_root
            .canonicalize()
            .map_err(|error| PlayError::backend(error.to_string()))?;
        let mut child = IpcPlayBackend::spawn(&executable)?;
        if let Err(error) = self.prepare_view(&mut child) {
            self.stderr_logs.append(&mut child.retire());
            return Err(error);
        }
        self.child = Some(child);
        self.executable = Some(executable);
        self.role = role;
        self.lease = lease;
        self.project_root = Some(project_root);
        Ok(())
    }

    /// Tell a child that has just started what the host set for its view.
    fn prepare_view(&self, child: &mut IpcPlayBackend) -> Result<(), PlayError> {
        if self.headless {
            return Ok(());
        }
        if let Some(viewport) = self.viewport {
            child.set_viewport(viewport)?;
        }
        if let Some(slots) = &self.frame_slots {
            child.share_frame_slots(clone_slots(slots)?)?;
        }
        if let Some(present) = &self.present {
            child.set_present(present.clone())?;
        }
        Ok(())
    }

    /// Start a child and the game in it. A game that does not enter leaves no
    /// child behind.
    fn start_game(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        self.start_project(start.project_root, start.role)?;
        self.run_mode = PlayRunMode::Paused;
        let result = self.proxy_mut()?.enter(start);
        if result.is_err() {
            self.drop_child();
        }
        result
    }

    fn stop_child(&mut self) -> Result<(), PlayError> {
        let stopped = self.child.as_mut().map_or(Ok(()), |child| child.exit());
        self.drop_child();
        stopped
    }

    fn stop_previous_child(&mut self) {
        if let Err(error) = self.stop_child() {
            tracing::warn!("previous Play session ended with an error: {error}");
        }
    }

    /// Retire the child and keep its last lines.
    fn drop_child(&mut self) {
        self.project_root = None;
        self.executable = None;
        self.role = RuntimeRole::Client;
        if let Some(mut child) = self.child.take() {
            self.stderr_logs.append(&mut child.retire());
        }
        self.lease = None;
    }
}

impl PlayModeBackend for PlayChild {
    fn set_viewport(&mut self, viewport: PlayViewport) -> Result<(), PlayError> {
        self.viewport = Some(viewport);
        if let Some(child) = self.listening_child() {
            child.set_viewport(viewport)?;
        }
        Ok(())
    }

    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        self.stop_previous_child();
        // An earlier child, as one that rendered a preview, wrote these: they
        // are not this game's.
        self.stderr_logs.clear();
        self.reentered = PlayStepResult::default();
        self.launch_values = start.launch_values.to_vec();
        self.unloaded_components = start.unloaded_components.to_vec();
        self.headless = start.view == InstanceView::Headless;
        self.start_game(start)
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        let mut result = self.proxy_mut()?.step(frames)?;
        put_in_front(&mut self.reentered.logs, &mut result.logs);
        put_in_front(&mut self.reentered.failed_loads, &mut result.failed_loads);
        put_in_front(&mut self.reentered.published_values, &mut result.published_values);
        Ok(result)
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.present = None;
        self.frame_slots = None;
        self.launch_values = Vec::new();
        self.unloaded_components = Vec::new();
        self.headless = false;
        self.reentered = PlayStepResult::default();
        self.stop_child()
    }

    fn take_stderr_logs(&mut self) -> Vec<PlayLog> {
        let mut logs = std::mem::take(&mut self.stderr_logs);
        if let Some(child) = &mut self.child {
            logs.append(&mut child.take_stderr_logs());
        }
        logs
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.proxy()?.snapshot()
    }

    fn ui_canvas_snapshots(&self) -> Result<Vec<PlayUICanvasSnapshot>, PlayError> {
        self.proxy()?.ui_canvas_snapshots()
    }

    fn snapshot_since(&mut self, query: PlayWorldQuery) -> Result<PlayWorldDiff, PlayError> {
        self.proxy_mut()?.snapshot_since(query)
    }

    fn camera_status(&self) -> Option<String> {
        self.child.as_ref().and_then(|child| child.camera_status())
    }

    fn new_instance(&self) -> Option<Box<dyn PlayModeBackend + Send>> {
        Some(Box::new(Self::new()))
    }

    fn input_state_since(&mut self, query: crate::PlayInputQuery) -> Result<crate::PlayInputDiff, PlayError> {
        self.proxy_mut()?.input_state_since(query)
    }

    fn inspection_session(&self) -> Option<PlaySessionId> {
        InspectionTransport::session(self)
    }

    fn inspect(&mut self, request: InspectionRequest) -> InspectionReply {
        InspectionTransport::capture(self, request)
    }

    fn inspection_command(&mut self, request: InspectionRequest) -> InspectionReply {
        InspectionTransport::command(self, request)
    }

    fn input_state(&self) -> Result<PlayInputState, PlayError> {
        self.proxy()?.input_state()
    }

    fn send_command(&mut self, script: &str, field: &str, value: &str) -> Result<(), PlayError> {
        self.proxy_mut()?.send_command(script, field, value)
    }

    fn send_input(&mut self, input: PlayInput) -> Result<(), PlayError> {
        self.proxy_mut()?.send_input(input)
    }

    fn render_frame(
        &mut self,
        world: &NodeFile,
        project_root: &Path,
        width: u32,
        height: u32,
        output: &Path,
    ) -> Result<RenderedFrame, PlayError> {
        let canonical = project_root
            .canonicalize()
            .map_err(|error| PlayError::backend(error.to_string()))?;
        if self.project_root.as_ref() != Some(&canonical) || self.is_spent() {
            // The child draws the host's picture, whatever game ran before it
            // and wherever that one showed its frames.
            self.headless = false;
            self.present = None;
            self.frame_slots = None;
            self.start_project(project_root, RuntimeRole::Client)?;
        }
        self.proxy_mut()?
            .render_frame(world, project_root, width, height, output)
    }

    fn bake_nav_mesh(
        &mut self,
        vertices: &[f32],
        indices: &[u32],
        params: &NavBakeParams,
    ) -> Result<NavBakeReport, PlayError> {
        if self.is_spent() {
            self.stop_previous_child();
        }
        if self.child.is_none() {
            self.child = Some(spawn_child()?);
        }
        self.proxy_mut()?.bake_nav_mesh(vertices, indices, params)
    }

    fn apply_node(&mut self, node: &NodeData, edit: &LiveNodeEdit) -> Result<(), PlayError> {
        self.proxy_mut()?.apply_node(node, edit)
    }

    fn delete_nodes(&mut self, ids: &[uuid::Uuid]) -> Result<(), PlayError> {
        self.proxy_mut()?.delete_nodes(ids)
    }

    fn duplicate_nodes(&mut self, ids: &[uuid::Uuid]) -> Result<Vec<uuid::Uuid>, PlayError> {
        self.proxy_mut()?.duplicate_nodes(ids)
    }

    fn reload_scripts(&mut self, project_root: &Path) -> Result<ScriptReloadResult, PlayError> {
        let (current, _lease) = project_executable(project_root, self.role)?;
        if reload_needs_restart(self.executable.as_deref(), &current) {
            let world = self.proxy()?.snapshot()?;
            let run_mode = self.run_mode;
            let launch_values = self.launch_values.clone();
            let unloaded_components = self.unloaded_components.clone();
            self.reentered = self.start_game(PlaySessionStart {
                role: self.role,
                launch_values: &launch_values,
                unloaded_components: &unloaded_components,
                ..PlaySessionStart::new(&world, project_root)
            })?;
            self.set_run_mode(run_mode)?;
            Ok(ScriptReloadResult {
                mode: acacia_scripting_core::ScriptReloadMode::Full,
                message: "Restarted Play with the project's compiled Rust scripts".to_owned(),
            })
        } else {
            self.proxy_mut()?.reload_scripts(project_root)
        }
    }

    fn refresh_imports(&mut self) -> Result<(), PlayError> {
        self.proxy_mut()?.refresh_imports()
    }

    fn set_present(&mut self, present: PresentTarget) -> Result<(), PlayError> {
        if let Some(child) = self.listening_child() {
            child.set_present(present.clone())?;
        }
        self.present = Some(present);
        Ok(())
    }

    fn share_frame_slots(&mut self, slots: SharedFrameSlots) -> Result<(), PlayError> {
        if let Some(child) = self.listening_child() {
            child.share_frame_slots(clone_slots(&slots)?)?;
        }
        self.frame_slots = Some(slots);
        Ok(())
    }

    fn set_run_mode(&mut self, mode: PlayRunMode) -> Result<(), PlayError> {
        self.proxy_mut()?.set_run_mode(mode)?;
        self.run_mode = mode;
        Ok(())
    }

    fn poll(&mut self, world: Option<PlayWorldQuery>) -> Result<PlayProgress, PlayError> {
        let mut progress = self.proxy_mut()?.poll(world)?;
        put_in_front(&mut self.reentered.logs, &mut progress.logs);
        put_in_front(&mut self.reentered.failed_loads, &mut progress.failed_loads);
        put_in_front(&mut self.reentered.published_values, &mut progress.published_values);
        Ok(progress)
    }

    fn target_frame_rate(&self) -> Option<u32> {
        self.child.as_ref().and_then(|child| child.target_frame_rate())
    }

    fn is_active(&self) -> bool {
        // Installing a backend asks this first, so an editor with no child has to
        // be able to answer it: refusing here would refuse to install the very
        // backend that carries the reason there is no child.
        self.child.as_ref().is_some_and(|child| child.is_active())
    }

    fn scripts_loaded(&self) -> bool {
        self.child.as_ref().is_some_and(|child| child.scripts_loaded())
    }
}

/// Spawn the child this editor is to speak to.
///
/// A named child wins: a developer running out of a cargo target directory, and
/// every harness that builds one, names it through `ACACIA_PLAY_CHILD_PATH`, and
/// the play crate owns what a named path has to be. With nothing named, the
/// child is the one the editor's install ships, or the one beside a cargo dev
/// build of the editor.
fn spawn_child() -> Result<IpcPlayBackend, PlayError> {
    spawn_child_with_timeout(REQUEST_TIMEOUT)
}

fn spawn_child_with_timeout(timeout: Duration) -> Result<IpcPlayBackend, PlayError> {
    if std::env::var_os(CHILD_PATH_VAR).is_some() {
        return IpcPlayBackend::from_env_with_timeout(timeout);
    }
    IpcPlayBackend::spawn_with_timeout(&installed_child()?, timeout)
}

/// How long a bake in a child of its own may take. A bake's length follows its
/// geometry, so it gets far longer than the deadline that catches a hung session.
const NAV_BAKE_TIMEOUT: Duration = Duration::from_secs(600);

/// Bake in a child of its own, which a caller can wait on from another thread
/// while a session and its child carry on.
pub fn bake_nav_mesh_in_new_child(
    vertices: &[f32],
    indices: &[u32],
    params: &NavBakeParams,
) -> Result<NavBakeReport, PlayError> {
    spawn_child_with_timeout(NAV_BAKE_TIMEOUT)?.bake_nav_mesh(vertices, indices, params)
}

/// The play child that ships with the running editor.
///
/// The absence is reported here rather than left to the spawn, because "no such
/// file" from the operating system names neither the file that was wanted nor a
/// way to get one.
fn installed_child() -> Result<PathBuf, PlayError> {
    let editor = std::env::current_exe().map_err(|error| {
        PlayError::backend(format!(
            "the editor cannot name its own executable, so it cannot find its play child: {error}"
        ))
    })?;
    let layout = InstallLayout::of_executable(&editor).ok_or_else(|| {
        PlayError::backend(format!(
            "the editor executable {} is in no directory to look for a play child in",
            editor.display()
        ))
    })?;
    let child = layout.tool(Tool::PlayChild);
    if child.is_file() {
        return Ok(child);
    }
    Err(PlayError::backend(match layout {
        InstallLayout::Bundle(_) => format!(
            "this install has no play child at {}; rebuild the bundle",
            child.display()
        ),
        InstallLayout::Flat(_) => format!(
            "there is no play child at {}; build one with `cargo build -p acacia-play-child`, or \
             name one with {CHILD_PATH_VAR}",
            child.display()
        ),
    }))
}

/// Code linked into the child can only change by starting a new executable. If the
/// running one is still current, only C# changed, and it reloads in place: a project
/// having Rust scripts is no reason to throw away its C# Patch and Full reloads.
pub(crate) fn reload_needs_restart(running: Option<&Path>, current: &Path) -> bool {
    running != Some(current)
}

/// The program Play runs for `role` of the project, with the lease that keeps a
/// published image. Only a client may run the prebuilt child, which is linked
/// as one.
pub(crate) fn project_executable(
    project_root: &Path,
    role: RuntimeRole,
) -> Result<(PathBuf, Option<ImageLease>), PlayError> {
    use acacia_project::native_plugins::{
        play_image::{PlayImageError, ProjectPlayImage},
        resolve_native_plugins,
    };

    let not_built = |reason: PlayImageError| match reason {
        // No build of the image makes an unreadable plugin crate readable.
        PlayImageError::NativePlugin(error) => PlayError::backend(error.to_string()),
        reason => PlayError::NativeScriptsNotBuilt {
            project_root: project_root.to_path_buf(),
            role,
            reason: reason.to_string(),
        },
    };
    let manifest = acacia_project::manifest::ProjectManifest::load(project_root)
        .map_err(|error| PlayError::backend(error.to_string()))?;
    let image = if role.is_server() {
        Some(ProjectPlayImage::load_server_for_play(project_root, &manifest).map_err(not_built)?)
    } else {
        let plugins = resolve_native_plugins(project_root, &manifest, None, &|| false)
            .map_err(|error| PlayError::backend(error.to_string()))?;
        ProjectPlayImage::load_for_play(project_root, &manifest, &plugins).map_err(not_built)?
    };
    if let Some(image) = image {
        let lease = image.lease().map_err(not_built)?;
        return Ok((image.executable, Some(lease)));
    }
    if let Some(path) = std::env::var_os(CHILD_PATH_VAR) {
        return Ok((PathBuf::from(path), None));
    }
    installed_child().map(|child| (child, None))
}

/// Move all of `earlier` to the front of `later`.
fn put_in_front<T>(earlier: &mut Vec<T>, later: &mut Vec<T>) {
    earlier.append(later);
    std::mem::swap(earlier, later);
}

fn clone_slots(slots: &SharedFrameSlots) -> Result<SharedFrameSlots, PlayError> {
    slots
        .try_clone()
        .map_err(|error| PlayError::FramesNotShared(format!("the frame slot handles cannot be copied: {error}")))
}

impl InspectionTransport for PlayChild {
    fn session(&self) -> Option<PlaySessionId> {
        self.child.as_ref().and_then(InspectionTransport::session)
    }

    fn capture(&mut self, request: InspectionRequest) -> InspectionReply {
        match &mut self.child {
            Some(child) => InspectionTransport::capture(child, request),
            None => Err(InspectionUnavailable::NoSession),
        }
    }

    fn command(&mut self, request: InspectionRequest) -> InspectionReply {
        match &mut self.child {
            Some(child) => InspectionTransport::command(child, request),
            None => Err(InspectionUnavailable::NoSession),
        }
    }
}
