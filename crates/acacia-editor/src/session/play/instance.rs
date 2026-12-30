//! One running game: the backend that runs it, and what the editor holds of
//! it. `PlayDomain` decides when Play as a whole may do something, and an
//! instance does it to its own game.

use std::path::Path;
use std::sync::Arc;

use acacia_asset::RuntimeRole;
use acacia_project::play_plan::InstanceView;

use crate::play::frame_ring::FrameRing;
use crate::play::{
    LiveNodeEdit, NavBakeParams, NavBakeReport, PlayError, PlayFailedLoad, PlayLaunchValue, PlayLog, PlayLogLevel,
    PlayModeBackend, PlayRunMode, PlaySessionStart, PlaySessionState, PlayViewport, RenderedFrame, ScriptReloadResult,
};

use super::frames::{FrameSharing, FrameSlotExporter, PlayFrames};
use super::game_window::GameWindow;
use super::input::{HeldInput, PlayInputView};
use super::role_content::RoleContent;
use super::waiting::WaitingGame;
use super::world::PlayWorld;
use super::{
    GameStart, GameViewSetup, InstanceLog, PlayAwaitedValue, PlayInstanceStatus, SessionPlayError,
    overlay_live_transforms,
};

/// One game of Play. The first one is there outside Play too, since its
/// backend also renders frames and bakes navmeshes for the editor.
#[derive(Debug, Default)]
pub(super) struct PlayInstance {
    name: String,
    role: RuntimeRole,
    /// What the game does not load, which others of its role do not either.
    pub(super) role_content: Arc<RoleContent>,
    /// Whether Play ends when this game does.
    essential: bool,
    /// Whether the game has no window, so it hears nothing of the Game View.
    pub(super) headless: bool,
    pub(super) state: PlaySessionState,
    /// The game to start, until its backend is told to.
    pub(super) waiting: Option<WaitingGame>,
    pub(super) backend: Option<Box<dyn PlayModeBackend + Send>>,
    /// The mode last sent to a backend that runs the game on a loop of its
    /// own, or `None` while the session is advanced by stepping it.
    own_loop: Option<PlayRunMode>,
    /// The Game View the session was last told of, so an unchanged one is
    /// not sent again.
    viewport_sent: Option<PlayViewport>,
    pub(super) key_labels_sent: bool,
    /// The editor's copy of the running world.
    pub(super) world: PlayWorld,
    pub(super) input: PlayInputView,
    /// What the game holds of the input the editor sent it.
    pub(super) held: HeldInput,
    /// The frame the game last reported it reached.
    pub(super) frame: u64,
    /// What the game last asked its window for.
    pub(super) game_window: GameWindow,
    /// The rings the backend presents its frames into, or `None` while it
    /// presents none and the Game View shows nothing of Play.
    frames: Option<PlayFrames>,
    /// Whether the rings made for the session keep their frames on the GPU.
    sharing: FrameSharing,
    /// Imported assets the game failed to decode, taken after each step and
    /// held until the host hands them to its import service.
    failed_loads: Vec<PlayFailedLoad>,
    /// What the game said and what its process wrote to its stderr, until the
    /// domain takes it.
    logs: Vec<PlayLog>,
    /// The newest value of each key the game published, in the order the keys
    /// came. A value can be a secret: only another game is given it.
    published_values: Vec<PlayLaunchValue>,
}

impl PlayInstance {
    pub(super) fn with_backend(backend: Box<dyn PlayModeBackend + Send>) -> Self {
        Self {
            backend: Some(backend),
            ..Self::default()
        }
    }

    pub(super) fn name(&self) -> &str {
        &self.name
    }

    pub(super) fn role(&self) -> RuntimeRole {
        self.role
    }

    pub(super) fn is_server(&self) -> bool {
        self.role.is_server()
    }

    pub(super) fn is_essential(&self) -> bool {
        self.essential
    }

    pub(super) fn status(&self) -> PlayInstanceStatus {
        PlayInstanceStatus {
            name: self.name.clone(),
            role: self.role,
            state: self.state,
            frame: self.frame,
            view: if self.headless {
                InstanceView::Headless
            } else {
                InstanceView::Window
            },
            waits_for: self.missing_values().to_vec(),
        }
    }

    /// Whether the game is still to start.
    pub(super) fn is_waiting(&self) -> bool {
        self.waiting.is_some()
    }

    /// What the game waits for before it starts.
    pub(super) fn missing_values(&self) -> &[PlayAwaitedValue] {
        self.waiting.as_ref().map_or(&[], WaitingGame::missing)
    }

    /// Whether the game runs, held still by a pause included.
    pub(super) fn is_running(&self) -> bool {
        matches!(self.state, PlaySessionState::Playing | PlaySessionState::Paused)
    }

    /// Whether the game started once and runs no more.
    pub(super) fn has_ended(&self) -> bool {
        !self.is_waiting() && !self.is_running()
    }

    /// Whether the game started and is not known to be gone.
    pub(super) fn has_entered(&self) -> bool {
        !self.is_waiting() && self.state.is_active()
    }

    /// Whether there is anything of the game to stop.
    pub(super) fn can_stop(&self) -> bool {
        self.has_entered() || self.has_active_backend()
    }

    pub(super) fn presents_frames(&self) -> bool {
        self.frames.is_some()
    }

    /// Whether a game without the focus still hears of the Game View: one
    /// that draws frames for it, or that heard of it before.
    pub(super) fn follows_game_view(&self) -> bool {
        self.is_running() && (self.presents_frames() || self.viewport_sent.is_some())
    }

    /// Whether the game could not use the textures shared with it.
    pub(super) fn refused_textures(&self) -> bool {
        self.sharing.refused()
    }

    pub(super) fn has_active_backend(&self) -> bool {
        self.backend.as_ref().is_some_and(|backend| backend.is_active())
    }

    pub(super) fn has_loaded_scripts(&self) -> bool {
        self.backend.as_ref().is_some_and(|backend| backend.scripts_loaded())
    }

    pub(super) fn backend(&self) -> Result<&(dyn PlayModeBackend + Send), SessionPlayError> {
        self.backend.as_deref().ok_or(SessionPlayError::NoBackend)
    }

    pub(super) fn backend_mut(&mut self) -> Result<&mut (dyn PlayModeBackend + Send + '_), SessionPlayError> {
        match self.backend.as_deref_mut() {
            Some(backend) => Ok(backend),
            None => Err(SessionPlayError::NoBackend),
        }
    }

    /// Hold nothing of the game before, and wait to start `game`.
    pub(super) fn start_over(&mut self, game: GameStart) {
        self.name = game.instance.name().to_owned();
        self.role = game.instance.role();
        self.essential = game.instance.essential();
        self.headless = game.instance.view() == InstanceView::Headless;
        self.waiting = Some(WaitingGame::new(game));
        self.published_values = Vec::new();
        self.state = PlaySessionState::Starting;
        self.held = HeldInput::default();
        self.key_labels_sent = false;
        self.own_loop = None;
        self.frames = None;
        self.frame = 0;
        self.game_window = Default::default();
        self.viewport_sent = None;
        self.reset_world();
    }

    /// Hold nothing more of the game once Play has ended. The first instance
    /// stays, and its backend then serves the editor, with the Game View's size.
    pub(super) fn leave_play(&mut self) {
        self.role = RuntimeRole::default();
        self.role_content = Arc::default();
        self.headless = false;
        self.published_values = Vec::new();
    }

    /// Start `game`. A refusal comes back as the backend raised it.
    pub(super) fn enter(
        &mut self,
        game: &WaitingGame,
        project_root: &Path,
        game_view: &GameViewSetup,
    ) -> Result<(), PlayError> {
        let entered = self.start(game, project_root, game_view);
        self.hear_stderr();
        entered
    }

    fn start(&mut self, game: &WaitingGame, project_root: &Path, game_view: &GameViewSetup) -> Result<(), PlayError> {
        let start = PlaySessionStart {
            world: game.world(),
            role: self.role,
            project_root,
            launch_values: game.launch_values(),
            view: game.view(),
            unloaded_components: self.role_content.unloaded_components(),
        };
        let backend = self
            .backend
            .as_mut()
            .expect("backend checked before world serialization");
        // The session learns its ring before it enters, so its first frame
        // already reaches the Game View. The Game View shows Play only as the
        // session draws it, so without a ring it stays empty.
        if !self.headless {
            self.frames = present_frames(&mut self.sharing, backend.as_mut(), game_view, &mut self.logs);
        }
        let mut outcome = backend.enter(start);
        // A session that cannot use the textures shared with it enters once
        // more, presenting through memory.
        if let Err(PlayError::FramesNotShared(reason)) = &outcome
            && self.frames.as_ref().is_some_and(PlayFrames::on_gpu)
        {
            self.sharing.refuse(reason.clone());
            self.logs.extend(backend.take_stderr_logs());
            self.frames = present_frames(&mut self.sharing, backend.as_mut(), game_view, &mut self.logs);
            outcome = backend.enter(start);
        }
        let outcome = outcome.and_then(|result| {
            self.send_key_labels(game_view)?;
            Ok(result)
        });
        let result = match self.finish_step(outcome, PlaySessionState::Playing) {
            Ok(result) => result,
            Err(error) => {
                self.frames = None;
                return Err(error);
            }
        };
        self.frame = result.frame;
        self.logs.extend(self.sharing.take_report());
        self.logs.extend(result.logs);
        self.failed_loads.extend(result.failed_loads);
        keep_newest(&mut self.published_values, result.published_values);
        // The session mapped its ring as it entered.
        self.unlink_ring();
        // A backend with a loop of its own enters paused, and the next step
        // starts it if Play is still running by then: an error in the enter
        // logs pauses Play first.
        let backend = self.backend.as_mut().expect("backend entered above");
        self.own_loop = backend
            .set_run_mode(PlayRunMode::Paused)
            .ok()
            .map(|()| PlayRunMode::Paused);
        Ok(())
    }

    pub(super) fn pause(&mut self) -> Result<(), SessionPlayError> {
        self.state = PlaySessionState::Paused;
        self.sync_loop()
            .map_err(|error| SessionPlayError::PauseFailed(Box::new(error)))
    }

    pub(super) fn resume(&mut self) -> Result<(), SessionPlayError> {
        self.state = PlaySessionState::Playing;
        self.sync_loop()
            .map_err(|error| SessionPlayError::ResumeFailed(Box::new(error)))
    }

    /// Send the Game View's size to the session. A session that draws its
    /// own frames gets a ring of the new size and scale too, and the Game
    /// View keeps showing the ring before until the session presents into it.
    pub(super) fn set_viewport(
        &mut self,
        viewport: PlayViewport,
        exporter: Option<&dyn FrameSlotExporter>,
    ) -> Result<(), SessionPlayError> {
        if self.headless || self.viewport_sent == Some(viewport) {
            return Ok(());
        }
        // A session that took a size before and refuses this one says so
        // once, not with every frame the Game View keeps it.
        if let Some(sent) = &mut self.viewport_sent {
            *sent = viewport;
        }
        self.send_viewport(viewport, exporter)
            .map_err(|error| SessionPlayError::ViewportUpdateFailed(Box::new(error)))?;
        self.viewport_sent = Some(viewport);
        Ok(())
    }

    fn send_viewport(
        &mut self,
        viewport: PlayViewport,
        exporter: Option<&dyn FrameSlotExporter>,
    ) -> Result<(), PlayError> {
        let backend = self.backend.as_mut().expect("backend checked above");
        backend.set_viewport(viewport)?;
        if self.frames.as_ref().is_some_and(|frames| !frames.fits(viewport)) {
            self.present_new_ring(viewport, exporter)?;
            // The session mapped the new ring before it answered.
            self.unlink_ring();
        }
        Ok(())
    }

    /// Have a paused game draw its world for the Game View that shows it from
    /// now on. The frame it drew last left its ring when the Game View showed
    /// it, and a paused game draws no next one.
    pub(super) fn draw_paused(&mut self, exporter: Option<&dyn FrameSlotExporter>) -> Result<(), SessionPlayError> {
        let Some(viewport) = self.viewport_sent.filter(|_| self.state == PlaySessionState::Paused) else {
            return Ok(());
        };
        self.present_new_ring(viewport, exporter)
            .map_err(|error| SessionPlayError::ViewportUpdateFailed(Box::new(error)))?;
        self.unlink_ring();
        Ok(())
    }

    /// Hand a session that draws its own frames a new ring of `viewport`'s
    /// size and scale. Its file stays until the caller knows the session
    /// maps it.
    fn present_new_ring(
        &mut self,
        viewport: PlayViewport,
        exporter: Option<&dyn FrameSlotExporter>,
    ) -> Result<(), PlayError> {
        let (Some(backend), Some(frames)) = (self.backend.as_mut(), self.frames.as_mut()) else {
            return Ok(());
        };
        let ring = self.sharing.present(backend.as_mut(), exporter, viewport)?;
        frames.replace(ring, viewport.scale_factor);
        Ok(())
    }

    fn unlink_ring(&mut self) {
        if let Some(frames) = &mut self.frames {
            frames.unlink();
        }
    }

    /// Whether the session runs on a loop of its own, as the play child does.
    pub(super) fn has_own_loop(&self) -> bool {
        self.own_loop.is_some()
    }

    /// The size a session that draws its own frames draws them at, while it
    /// is active.
    pub(super) fn frame_size(&self) -> Option<(u32, u32)> {
        self.frames
            .as_ref()
            .filter(|_| self.state.is_active())
            .map(PlayFrames::size)
    }

    /// The ring holding the frame the Game View shows, while a session that
    /// draws its own frames is active.
    pub(super) fn frames(&self) -> Option<&FrameRing> {
        self.frames
            .as_ref()
            .filter(|_| self.state.is_active())
            .map(PlayFrames::shown)
    }

    /// Advance the session by `frames` frames, or, while Play runs on the
    /// backend's own loop, collect what that loop did since the last call.
    /// The world travels with the step while a panel shows it.
    pub(super) fn step(&mut self, frames: u32, game_view: &GameViewSetup) -> Result<(), SessionPlayError> {
        let stepped = self.advance(frames, game_view);
        self.hear_stderr();
        stepped
    }

    fn advance(&mut self, frames: u32, game_view: &GameViewSetup) -> Result<(), SessionPlayError> {
        let resume_state = match self.state {
            PlaySessionState::Playing => PlaySessionState::Playing,
            _ => PlaySessionState::Paused,
        };
        if let Err(error) = self.send_key_labels(game_view).and_then(|()| self.sync_loop()) {
            return Err(SessionPlayError::StepFailed(Box::new(error)));
        }
        self.state = PlaySessionState::Stepping;
        let query = self.world_query();
        let backend = self.backend.as_mut().expect("backend checked above");
        let (logs, outcome, world, camera_status) = if self.own_loop == Some(PlayRunMode::Running) {
            match backend.poll(query) {
                Ok(progress) => {
                    self.frame = progress.frame;
                    self.game_window.report(&progress);
                    self.failed_loads.extend(progress.failed_loads);
                    keep_newest(&mut self.published_values, progress.published_values);
                    let outcome = progress
                        .runtime_error
                        .map_or(Ok(()), |error| Err(PlayError::backend(error)));
                    (progress.logs, outcome, progress.world, progress.camera_status)
                }
                Err(error) => (Vec::new(), Err(error), None, None),
            }
        } else {
            match backend.step(frames) {
                Ok(result) => {
                    self.frame = result.frame;
                    self.failed_loads.extend(result.failed_loads);
                    keep_newest(&mut self.published_values, result.published_values);
                    // A backend with a loop of its own reports what its game
                    // asks its window for in its polls, as it changes.
                    if self.own_loop.is_none() {
                        self.game_window.read(&**backend);
                    }
                    let world = query.map(|query| backend.snapshot_since(query));
                    let camera_status = backend.camera_status();
                    (result.logs, Ok(()), world, camera_status)
                }
                Err(error) => (Vec::new(), Err(error), None, None),
            }
        };
        if let Some(frames) = &mut self.frames {
            frames.settle();
        }
        let outcome = self
            .finish_step(outcome, resume_state)
            .map_err(|error| SessionPlayError::StepFailed(Box::new(error)));
        let world = if outcome.is_ok() {
            self.accept_stepped_world(query, world, camera_status).map(|_| ())
        } else {
            Ok(())
        };
        // A resize the session refused the textures for says so here.
        self.logs.extend(self.sharing.take_report());
        self.logs.extend(logs);
        outcome.and(world)
    }

    /// Bring a backend's own loop in line with the session: it runs while
    /// Play does and holds still otherwise.
    fn sync_loop(&mut self) -> Result<(), PlayError> {
        let Some(current) = self.own_loop else {
            return Ok(());
        };
        let wanted = if self.state == PlaySessionState::Playing {
            PlayRunMode::Running
        } else {
            PlayRunMode::Paused
        };
        if current == wanted {
            return Ok(());
        }
        self.backend
            .as_mut()
            .expect("a backend with a loop of its own is installed")
            .set_run_mode(wanted)?;
        self.own_loop = Some(wanted);
        // What a running loop did after its last poll is still unread.
        if current == PlayRunMode::Running {
            self.world_may_change();
        }
        Ok(())
    }

    pub(super) fn exit(&mut self) -> Result<(), SessionPlayError> {
        self.state = PlaySessionState::Stopping;
        self.own_loop = None;
        let outcome = self.backend.as_mut().expect("backend checked above").exit();
        self.hear_stderr();
        self.frames = None;
        self.frame = 0;
        self.viewport_sent = None;
        self.reset_world();
        self.state = match outcome {
            Ok(()) => PlaySessionState::Stopped,
            Err(_) => self.failed_state(),
        };
        outcome.map_err(|error| SessionPlayError::ExitFailed(Box::new(error)))
    }

    pub(super) fn snapshot(&self) -> Result<acacia_node::NodeFile, SessionPlayError> {
        let backend = self.backend()?;
        if !self.state.is_active() {
            return Err(SessionPlayError::NoActiveSession);
        }
        backend
            .snapshot()
            .map_err(|error| SessionPlayError::SnapshotFailed(Box::new(error)))
    }

    pub(super) fn send_command(&mut self, script: &str, field: &str, value: &str) -> Result<(), SessionPlayError> {
        let backend = self.backend_mut()?;
        backend
            .send_command(script, field, value)
            .map_err(|error| SessionPlayError::SendCommandFailed(Box::new(error)))?;
        self.world_may_change();
        Ok(())
    }

    pub(super) fn render_frame(
        &mut self,
        world: &mut acacia_node::NodeFile,
        project_root: &Path,
        width: u32,
        height: u32,
        output: &Path,
    ) -> Result<RenderedFrame, SessionPlayError> {
        if self.headless {
            return Err(SessionPlayError::GameHasNoPicture);
        }
        // A session that draws its own frames answers with the frame it drew,
        // so only one the editor draws needs the live transforms.
        if self.has_active_backend() && self.frames.is_none() {
            let backend = self.backend.as_ref().expect("backend checked above");
            if let Ok(live) = backend.snapshot() {
                overlay_live_transforms(world, &live);
            }
        }
        let rendered = self
            .backend
            .as_mut()
            .expect("backend checked before world serialization")
            .render_frame(world, project_root, width, height, output);
        let frame = rendered
            .inspect_err(|error| self.keep_failed_load(error))
            .map_err(|error| SessionPlayError::RenderFailed(Box::new(error)))?;
        self.failed_loads.extend(frame.failed_loads.iter().cloned());
        Ok(frame)
    }

    /// Bake with the game's backend. The program of a server does not bake
    /// for the editor, so a backend beside it does.
    pub(super) fn bake_nav_mesh(
        &mut self,
        vertices: &[f32],
        indices: &[u32],
        params: &NavBakeParams,
    ) -> Result<NavBakeReport, SessionPlayError> {
        let mut beside;
        let backend: &mut (dyn PlayModeBackend + Send) = if self.is_server() {
            beside = self
                .backend()?
                .new_instance()
                .ok_or(SessionPlayError::ServerBakesNoNavMesh)?;
            beside.as_mut()
        } else {
            self.backend_mut()?
        };
        backend
            .bake_nav_mesh(vertices, indices, params)
            .map_err(|error| SessionPlayError::NavMeshBakeFailed(Box::new(error)))
    }

    /// Do `edit` of `node` to the running node, and say whether the game holds
    /// what it names. One that does not, because of its role, is not asked.
    pub(super) fn apply_node(&mut self, node: &acacia_node::NodeData, edit: &LiveNodeEdit) -> Result<bool, PlayError> {
        let Some(node) = self.role_content.node_for_game(node, edit) else {
            return Ok(false);
        };
        self.backend
            .as_mut()
            .expect("active backend checked above")
            .apply_node(&node, edit)?;
        self.world_may_change();
        Ok(true)
    }

    pub(super) fn reload_scripts(
        &mut self,
        project_root: &Path,
        game_view: &GameViewSetup,
    ) -> Result<ScriptReloadResult, SessionPlayError> {
        let backend = self.backend.as_mut().expect("backend checked above");
        // A restarted child must receive its input metadata before it can
        // poll its first frame. The reload restores the backend's current mode.
        if self.own_loop == Some(PlayRunMode::Running) {
            backend
                .set_run_mode(PlayRunMode::Paused)
                .map_err(|error| SessionPlayError::Backend(Box::new(error)))?;
            self.own_loop = Some(PlayRunMode::Paused);
        }
        // A reload may restart the session in a new process, which maps the
        // ring by its path, so it gets a ring whose file stays until the
        // reload is done.
        self.present_new_ring(game_view.viewport, game_view.frame_exporter.as_deref())
            .map_err(|error| SessionPlayError::Backend(Box::new(error)))?;
        let result = self
            .backend
            .as_mut()
            .expect("backend checked above")
            .reload_scripts(project_root)
            .map_err(|error| SessionPlayError::Backend(Box::new(error)));
        self.hear_stderr();
        self.unlink_ring();
        if result.is_ok() || !self.has_active_backend() {
            // A reload may restart the session, which then holds neither the
            // Game View's size nor a record of the world it sent, and the game
            // asks for its cursor and its text input again.
            self.viewport_sent = None;
            self.game_window = Default::default();
            self.reset_world();
            self.key_labels_sent = false;
        }
        if result.is_ok() {
            self.send_key_labels(game_view)
                .and_then(|()| self.sync_loop())
                .map_err(|error| SessionPlayError::Backend(Box::new(error)))?;
        } else if self.has_active_backend() {
            // Restore the game's own loop if we paused it for the reload, so
            // the live game runs on without waiting for the next step.
            let _ = self.sync_loop();
        }
        result
    }

    pub(super) fn take_failed_loads(&mut self) -> Vec<PlayFailedLoad> {
        std::mem::take(&mut self.failed_loads)
    }

    pub(super) fn keep_failed_loads(&mut self, loads: Vec<PlayFailedLoad>) {
        self.failed_loads.extend(loads);
    }

    /// Keep what the game's process wrote to its stderr since the last call,
    /// the last lines of one that is gone among them.
    fn hear_stderr(&mut self) {
        if let Some(backend) = &mut self.backend {
            self.logs.extend(backend.take_stderr_logs());
        }
    }

    pub(super) fn take_logs(&mut self) -> Vec<InstanceLog> {
        let name = &self.name;
        let frame = self.frame;
        self.logs
            .drain(..)
            .map(|log| InstanceLog {
                instance: name.clone(),
                frame,
                log,
            })
            .collect()
    }

    pub(super) fn published_values(&self) -> &[PlayLaunchValue] {
        &self.published_values
    }

    /// Hand what the panels asked of this game to `next`, which they show
    /// from now on. Nothing reads this game's world and input any more, so
    /// it is asked for neither.
    pub(super) fn hand_panels_to(&mut self, next: &mut Self) {
        self.world.hand_panels_to(&mut next.world);
        self.input.hand_panel_to(&mut next.input);
    }

    pub(super) fn refresh_imports(&mut self) -> Result<(), SessionPlayError> {
        self.backend_mut()?
            .refresh_imports()
            .map_err(|error| SessionPlayError::RefreshImportsFailed(Box::new(error)))
    }

    /// The state the game is in once `outcome` came of entering or stepping
    /// it.
    fn finish_step<T>(
        &mut self,
        outcome: Result<T, PlayError>,
        success_state: PlaySessionState,
    ) -> Result<T, PlayError> {
        self.state = match &outcome {
            Ok(_) => success_state,
            Err(error) => {
                self.keep_failed_load(error);
                self.failed_state()
            }
        };
        outcome
    }

    /// Leave a game that is still to start unstarted, in `state`.
    pub(super) fn stop_waiting(&mut self, state: PlaySessionState) {
        if self.waiting.take().is_some() {
            self.state = state;
        }
    }

    fn failed_state(&self) -> PlaySessionState {
        state_after_failure(self.has_active_backend())
    }

    /// Keep the load an error names as one that did not decode.
    fn keep_failed_load(&mut self, error: &PlayError) {
        if let PlayError::Undecodable { load, .. } = error {
            self.failed_loads.push(load.clone());
        }
    }
}

/// The state a failure leaves a game, or Play as a whole, in: while a
/// backend still runs, it waits for Play to stop it.
pub(super) fn state_after_failure(backend_active: bool) -> PlaySessionState {
    if backend_active {
        PlaySessionState::Stopping
    } else {
        PlaySessionState::Failed
    }
}

/// Take each of `newer` in the place of the value of the same key.
fn keep_newest(values: &mut Vec<PlayLaunchValue>, newer: Vec<PlayLaunchValue>) {
    for newer in newer {
        match values.iter_mut().find(|value| value.key == newer.key) {
            Some(value) => *value = newer,
            None => values.push(newer),
        }
    }
}

/// Present into a new ring of the Game View's size, or log why the Game View
/// cannot show Play.
fn present_frames(
    sharing: &mut FrameSharing,
    backend: &mut (dyn PlayModeBackend + Send),
    game_view: &GameViewSetup,
    logs: &mut Vec<PlayLog>,
) -> Option<PlayFrames> {
    let viewport = game_view.viewport;
    match sharing.present(backend, game_view.frame_exporter.as_deref(), viewport) {
        Ok(ring) => Some(PlayFrames::new(ring, viewport.scale_factor)),
        Err(error) => {
            logs.push(PlayLog::new(
                PlayLogLevel::Warn,
                format!("The Game View cannot show Play: {error}"),
                "play",
            ));
            None
        }
    }
}
