use std::cell::{Cell, RefCell};
use std::rc::Rc;

use acacia_asset::RuntimeRole;
use acacia_editor::dock::controller::DockState;
use acacia_editor::play::{PlayError, PlayViewport};
use acacia_editor::session::{
    EditorCommandResult, EditorJobId, EditorJobKind, EditorJobStatus, EditorSession, PlayStatus,
};
use acacia_editor_protocol::routes::PlayAction;

use crate::background_work::BackgroundWorkCoordinator;
use crate::builds::{BuildFollowUp, BuildRoles, ScriptBuildStart};
use crate::editor_events::{EditorEvents, PlayModeHook};
use crate::game_view_metrics::RenderBufferMetrics;
use crate::play_builds::{PendingPlayBuilds, missing_native_plugins};
use crate::play_runtime::{PlayActionError, enter_play, exit_play};
use crate::render_coordinator::{RenderCoordinator, VIEWPORT_SETTLE_FRAME_REQUESTS};

mod workflow;
pub use workflow::{PlayBuildProgress, RebuildDecision};

/// Which stop hooks this presentation still owes, independently of whether a
/// backend has already died. Clones share the same delivery state.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PlayHooks {
    Edit,
    Active,
    Exiting,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum BuildEntry {
    #[default]
    Idle,
    Waiting,
    Cancelled,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum CheckedBuild {
    #[default]
    Idle,
    Watching(EditorJobId),
    Refreshing,
}

/// Projects the session-owned play lifecycle onto the visible editor surfaces.
///
/// The session remains the sole play authority. This coordinator owns only the
/// host effects that every visible play entry point must apply identically:
/// chrome state, renderer snapshots, frame requests, and Game View selection.
#[derive(Clone)]
pub struct PlayPresentation {
    build_gate: Rc<RefCell<crate::play_builds::PlayBuildGate>>,
    build_entry: Rc<Cell<BuildEntry>>,
    checked_build: Rc<Cell<CheckedBuild>>,
    session: Rc<RefCell<EditorSession>>,
    render: RenderCoordinator,
    dock: Rc<RefCell<DockState>>,
    /// The tab the Game View took the place of when Play began.
    replaced_tab: Rc<RefCell<Option<String>>>,
    /// Where the play-mode hooks run.
    events: Rc<EditorEvents>,
    hooks: Rc<Cell<PlayHooks>>,
}

impl PlayPresentation {
    pub fn new(
        session: &Rc<RefCell<EditorSession>>,
        render: &RenderCoordinator,
        dock: &Rc<RefCell<DockState>>,
        events: &Rc<EditorEvents>,
    ) -> Self {
        Self {
            build_gate: Rc::default(),
            build_entry: Rc::default(),
            checked_build: Rc::default(),
            session: Rc::clone(session),
            render: render.clone(),
            dock: Rc::clone(dock),
            replaced_tab: Rc::default(),
            events: Rc::clone(events),
            hooks: Rc::new(Cell::new(if session.borrow().play_session_state().can_enter() {
                PlayHooks::Edit
            } else {
                PlayHooks::Active
            })),
        }
    }

    pub fn begin_build_check(&self) -> Result<bool, crate::play_builds::PlayBuildGateError> {
        if self.build_entry.get() == BuildEntry::Waiting {
            self.cancel_build_check();
            return Ok(false);
        }
        let started = self.build_gate.borrow_mut().begin(
            std::path::Path::new(self.session.borrow().project_path()),
            self.play_roles(),
        )?;
        if started {
            let job = self.session.borrow().jobs().into_iter().rev().find(|job| {
                job.status == EditorJobStatus::Running
                    && matches!(
                        job.kind,
                        EditorJobKind::BuildScripts | EditorJobKind::BuildNativePlugins
                    )
            });
            self.checked_build
                .set(job.map_or(CheckedBuild::Idle, |job| CheckedBuild::Watching(job.id)));
        } else if self.checked_build.get() != CheckedBuild::Idle {
            self.cancel_build_check();
        }
        Ok(started)
    }

    /// The roles of the games the chosen plan starts. There are none when Play
    /// cannot start the plan: nothing is built for it, and entering Play says
    /// why it is refused.
    fn play_roles(&self) -> BuildRoles {
        self.session
            .borrow()
            .chosen_play_roles()
            .map(BuildRoles::from_iter)
            .unwrap_or_default()
    }

    pub fn poll_build_check(&self) -> crate::play_builds::PlayBuildPoll {
        self.build_gate
            .borrow_mut()
            .poll(std::path::Path::new(self.session.borrow().project_path()))
    }

    #[cfg(test)]
    pub(crate) fn wait_for_build_check(&self) {
        self.build_gate.borrow_mut().wait_for_worker();
    }

    pub fn take_pending_builds(&self) -> Option<crate::play_builds::PendingPlayBuilds> {
        self.build_gate
            .borrow_mut()
            .take_pending(std::path::Path::new(self.session.borrow().project_path()))
    }

    pub fn cancel_build_check(&self) {
        self.build_gate.borrow_mut().cancel();
        self.checked_build.set(CheckedBuild::Idle);
        if self.build_entry.get() == BuildEntry::Waiting {
            self.build_entry.set(BuildEntry::Cancelled);
        }
    }

    pub fn build_then_play(
        &self,
        background: &BackgroundWorkCoordinator,
        pending: PendingPlayBuilds,
        surface: Option<RenderBufferMetrics>,
    ) -> Result<Option<ScriptBuildStart>, PlayActionError> {
        if let Some(start) = self.wait_for_running_build(background, pending, true) {
            return Ok(Some(start));
        }
        let mut start = {
            let mut session = self.session.borrow_mut();
            if pending.native_plugins.any() {
                background.start_native_plugin_build(
                    &mut session,
                    pending.native_plugins,
                    BuildFollowUp::scripts_then_play(pending.scripts),
                )
            } else if pending.scripts.any() {
                background.start_script_build(&mut session, pending.scripts, true)
            } else {
                drop(session);
                self.apply(surface, PlayAction::Enter)?;
                return Ok(None);
            }
        };
        if start.worker_started {
            self.build_entry.set(BuildEntry::Waiting);
        }
        if !start.worker_started && start.result.is_success() {
            // Packages can change while the rebuild prompt is open. A successful
            // empty build still completes the user's request to enter Play.
            self.apply(surface, PlayAction::Enter)?;
        } else {
            let label = match (pending.native_plugins.any(), pending.scripts.any()) {
                (true, true) => "Build Plugins and Build Scripts",
                (true, false) => "Build Plugins",
                _ => "Build Scripts",
            };
            let entry = if start.worker_started {
                acacia_editor::state::ConsoleEntry::info(
                    format!("Play needs an up-to-date build; running {label} first."),
                    "play",
                )
            } else {
                acacia_editor::state::ConsoleEntry::error(
                    format!("Play needs an up-to-date build. {}", start.result.message),
                    "play",
                )
            };
            self.session.borrow_mut().push_console_entry(entry);
            start
                .result
                .extend_refresh([acacia_editor::session::EditorRefreshHint::Console]);
        }
        Ok(Some(start))
    }

    /// The roles to build after Play refused a game over the missing native
    /// build of `refused`: that one, and each other the chosen plan starts
    /// whose native build is missing. This looks at the builds as they are,
    /// since a build or another plan can follow the check before a start.
    pub(crate) fn roles_to_recover(&self, refused: RuntimeRole) -> BuildRoles {
        let refused = BuildRoles::from(refused);
        let others = self.play_roles().without(refused);
        let session = self.session.borrow();
        refused.with(missing_native_plugins(
            std::path::Path::new(session.project_path()),
            others,
        ))
    }

    /// Recover an unbuilt native plugin or program through one build job of
    /// every role that lacks its own. Managed script rebuilds remain an
    /// explicit choice in the rebuild prompt.
    pub fn enter_or_build_native_plugins(
        &self,
        background: &BackgroundWorkCoordinator,
        surface: Option<RenderBufferMetrics>,
    ) -> Result<Option<ScriptBuildStart>, PlayActionError> {
        let error = match self.apply(surface, PlayAction::Enter) {
            Ok(_) => return Ok(None),
            Err(error) => error,
        };
        let Some(role) = crate::play_runtime::missing_build_role(error.play_error()) else {
            return Err(error);
        };
        let pending = PendingPlayBuilds {
            native_plugins: self.roles_to_recover(role),
            scripts: BuildRoles::default(),
        };
        self.build_then_play(background, pending, surface)
    }

    pub fn game_view_size(&self) -> acacia_editor::presentation::GameViewSize {
        self.session.borrow().game_view_size()
    }

    pub fn dock(&self) -> &Rc<RefCell<DockState>> {
        &self.dock
    }

    pub fn status(&self) -> PlayStatus {
        self.session.borrow().play_status()
    }

    pub(crate) fn report_error(&self, message: &str) {
        self.session
            .borrow_mut()
            .push_console_entry(acacia_editor::state::ConsoleEntry::error(message, "play"));
    }

    pub fn can_step_once(&self) -> bool {
        self.session.borrow().play_session_state().is_paused()
    }

    pub fn toggle_pause(&self) -> Result<PlayStatus, acacia_editor::session::SessionPlayError> {
        if self.session.borrow().play_session_state().is_paused() {
            self.resume()?;
        } else {
            self.pause()?;
        }
        Ok(self.status())
    }

    /// Apply one play action, reporting a failure as the play error behind it.
    /// Enter is the reason the error is not a message: the play flow answers a
    /// refusal over an unbuilt native plugin by building it, and it recognizes
    /// that refusal by its variant.
    pub fn apply(
        &self,
        surface: Option<RenderBufferMetrics>,
        action: PlayAction,
    ) -> Result<PlayStatus, PlayActionError> {
        match action {
            PlayAction::Enter => {
                if !self.session.borrow().play_session_state().can_enter() {
                    return Err(PlayError::backend("play session is already active").into());
                }
                self.enter(surface)?;
            }
            PlayAction::Stop => {
                self.cancel_build_check();
                if self.session.borrow().play_session_state().can_stop() {
                    self.exit().map_err(|error| PlayError::backend(error.to_string()))?;
                } else {
                    self.render.request_viewport(VIEWPORT_SETTLE_FRAME_REQUESTS);
                }
            }
            PlayAction::Pause => {
                self.pause().map_err(|error| PlayError::backend(error.to_string()))?;
            }
            PlayAction::Resume => {
                self.resume().map_err(|error| PlayError::backend(error.to_string()))?;
            }
            PlayAction::Step => {
                if !self.can_step_once() {
                    return Err(PlayError::backend("play session must be Paused before it can step").into());
                }
                self.step(surface, 1)
                    .map_err(|error| PlayError::backend(error.to_string()))?;
            }
            PlayAction::State => {}
        }
        Ok(self.status())
    }

    /// Enter with the chosen plan, as [`enter_plan`](Self::enter_plan) does.
    pub fn enter(&self, surface: Option<RenderBufferMetrics>) -> Result<EditorCommandResult, PlayActionError> {
        self.enter_plan(surface, None)
    }

    /// Enter through the canonical session command, with `plan` or the chosen
    /// one, and apply its visible side effects. The returned command is
    /// unchanged, including its message and refresh hints, so a visible
    /// host-route adapter can encode it directly.
    pub fn enter_plan(
        &self,
        surface: Option<RenderBufferMetrics>,
        plan: Option<&str>,
    ) -> Result<EditorCommandResult, PlayActionError> {
        self.cancel_build_check();
        let entering = self.session.borrow().play_session_state().can_enter();
        if entering {
            self.render.clear_timeline_scrub();
            self.hooks.set(PlayHooks::Active);
            self.events.run_hooks(PlayModeHook::ExitingEditMode, &self.session);
        }
        let current = self.session.borrow().play_viewport();
        let viewport = surface.map_or(
            PlayViewport {
                width: 1,
                height: 1,
                ..current
            },
            |surface| surface.play_viewport(current),
        );
        let result = enter_play(&mut self.session.borrow_mut(), viewport, plan, |world| {
            self.render.seed_play_world(world)
        });
        // Play did not start, so the code that left edit mode is back in it,
        // unless the cleanup could not stop the runtime: the next Stop then
        // finishes the transition and runs the hooks.
        if entering && result.is_err() && self.session.borrow().play_session_state().can_enter() {
            self.entered_edit();
        }
        let result = result?;

        // Entering play visibly steers every entry point to Game View, and
        // stopping gives the tab back to the panel it replaced.
        let mut dock = self.dock.borrow_mut();
        *self.replaced_tab.borrow_mut() = dock.selected_beside(acacia_editor::panels::GAME_VIEW);
        if dock.select_panel(acacia_editor::panels::GAME_VIEW) {
            self.save_dock(&dock);
        }
        Ok(result)
    }

    /// Give the Game View's tab back to the panel Play replaced, once Play has
    /// stopped. A tab the user picked while it ran stays, as does the Game
    /// View when Play began on it. Returns whether the dock or a pending hook
    /// lifecycle changed, so a tick publishes edits made by those hooks.
    pub fn restore_tab_after_play(&self) -> bool {
        if !self.session.borrow().play_session_state().can_enter() {
            if self.hooks.get() == PlayHooks::Edit {
                self.hooks.set(PlayHooks::Active);
            }
            return false;
        }
        // A crash has already stopped the backend. Finish its hooks before the
        // next event delivery or code reload, even when no tab was replaced.
        let hooks_pending = self.hooks.get() != PlayHooks::Edit;
        self.begin_stop();
        if !self.session.borrow().play_session_state().can_enter() {
            return hooks_pending;
        }
        let restored = {
            let panel = self.replaced_tab.borrow_mut().take();
            panel.is_some_and(|panel| {
                let mut dock = self.dock.borrow_mut();
                let restored = dock.select_panel_in_place_of(&panel, acacia_editor::panels::GAME_VIEW);
                if restored {
                    self.save_dock(&dock);
                }
                restored
            })
        };
        self.entered_edit();
        restored || hooks_pending
    }

    fn begin_stop(&self) {
        let stopping = self.session.borrow().play_session_state().can_stop();
        if self.hooks.get() != PlayHooks::Exiting && (self.hooks.get() == PlayHooks::Active || stopping) {
            self.hooks.set(PlayHooks::Exiting);
            self.events.run_hooks(PlayModeHook::ExitingPlayMode, &self.session);
        }
    }

    fn entered_edit(&self) {
        if self.hooks.replace(PlayHooks::Edit) != PlayHooks::Edit {
            self.events.run_hooks(PlayModeHook::EnteringEditMode, &self.session);
        }
    }

    fn save_dock(&self, dock: &DockState) {
        if let Err(error) = dock.save() {
            tracing::error!("failed to save dock layout: {error}");
            self.session
                .borrow_mut()
                .push_console_entry(acacia_editor::state::ConsoleEntry::error(
                    format!("Failed to save dock layout: {error}"),
                    "dock",
                ));
        }
    }

    /// Exit through the canonical session command, restore authoring pixels
    /// and give back the tab Play replaced.
    pub fn exit(&self) -> Result<EditorCommandResult, crate::play_runtime::ExitPlayError> {
        self.cancel_build_check();
        let stopping = self.session.borrow().play_session_state().can_stop();
        if stopping {
            self.begin_stop();
        }
        let result = exit_play(
            &mut self.session.borrow_mut(),
            || self.render.clear_timeline_scrub(),
            |world| self.render.restore_play_world(world),
        );
        if result.is_ok() {
            self.render.request_viewport(VIEWPORT_SETTLE_FRAME_REQUESTS);
        }
        // Also after a stop that failed part way, once Play is no longer running.
        if stopping && self.session.borrow().play_session_state().can_enter() {
            self.restore_tab_after_play();
        }
        result
    }

    /// Pause through the canonical session command and project the new chrome.
    pub fn pause(&self) -> Result<EditorCommandResult, acacia_editor::session::SessionPlayError> {
        let result = self.session.borrow_mut().pause_play_mode();
        self.restore_tab_after_play();
        result
    }

    pub fn resume(&self) -> Result<EditorCommandResult, acacia_editor::session::SessionPlayError> {
        let result = self.session.borrow_mut().resume_play_mode();
        self.restore_tab_after_play();
        result
    }

    /// Step one or more frames through the canonical session command, then
    /// project the resulting runtime snapshot onto the scene view; the Game
    /// View shows the frame the session drew. Unlike the toolbar/live
    /// adapters, this accepts both Playing and Paused, matching
    /// `Session.Application.StepFrame` exactly.
    pub fn step(
        &self,
        surface: Option<RenderBufferMetrics>,
        frames: u32,
    ) -> Result<EditorCommandResult, acacia_editor::session::SessionPlayError> {
        let stepped = {
            let mut session = self.session.borrow_mut();
            let viewport = surface.map(|surface| surface.play_viewport(session.play_viewport()));
            session.step_play_frame(frames.max(1), viewport)
        };
        self.restore_tab_after_play();
        let (result, frame) = stepped?;
        // What the editor cannot show of the frame, such as a node the game
        // spawned, goes to the console as a tick reports it, and the step
        // still succeeds with the rest shown.
        if let Err(error) = self.render.apply_play_snapshot(&frame) {
            self.session
                .borrow_mut()
                .push_console_entry(acacia_editor::state::ConsoleEntry::error(error.to_string(), "play"));
        }
        Ok(result)
    }
}

#[cfg(test)]
#[path = "tests/play_presentation.rs"]
mod tests;
