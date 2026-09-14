use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::play::PlayError;
use acacia_editor::session::{EditorCommandResult, EditorSession, PlayStatus};
use acacia_editor_protocol::routes::PlayAction;
use slint::ComponentHandle;

use crate::{GameViewContract, MainWindow};
use acacia_editor::dock::controller::DockState;

use super::super::floating_windows::FloatingWindows;
use super::super::game_view_metrics::{
    game_view_render_metrics_with_fallback, ViewportSurfaceMetrics,
};
use super::super::play_runtime::{enter_play, exit_play};
use super::super::play_session::sync_play_session_state;
use super::super::viewport_surfaces::{game_view_size_from_surfaces, viewport_size_from_surfaces};
use super::super::{RenderCoordinator, VIEWPORT_SETTLE_FRAME_REQUESTS};
use acacia_editor_host::play_runtime::PlayActionError;

/// Projects the session-owned play lifecycle onto the visible editor surfaces.
///
/// The session remains the sole play authority. This coordinator owns only the
/// shell effects that every visible play entry point must apply identically:
/// chrome state, renderer snapshots, frame requests, and Game View selection.
#[derive(Clone)]
pub(in crate::app) struct PlayPresentation {
    session: Rc<RefCell<EditorSession>>,
    render: RenderCoordinator,
    dock: Rc<RefCell<DockState>>,
}

impl PlayPresentation {
    pub(in crate::app) fn new(
        session: &Rc<RefCell<EditorSession>>,
        render: &RenderCoordinator,
        dock: &Rc<RefCell<DockState>>,
    ) -> Self {
        Self {
            session: Rc::clone(session),
            render: render.clone(),
            dock: Rc::clone(dock),
        }
    }

    pub(in crate::app) fn status(&self) -> PlayStatus {
        self.session.borrow().play_status()
    }

    pub(in crate::app) fn can_step_once(&self) -> bool {
        self.session.borrow().play_session_state().is_paused()
    }

    pub(in crate::app) fn toggle_pause(
        &self,
        window: &MainWindow,
        floating_windows: &FloatingWindows,
    ) -> Result<PlayStatus, String> {
        if self.session.borrow().play_session_state().is_paused() {
            self.resume(window, floating_windows)?;
        } else {
            self.pause(window, floating_windows)?;
        }
        Ok(self.status())
    }

    /// Apply one play action, reporting a failure as the play error behind it.
    /// Enter is the reason the error is not a message: the play flow answers a
    /// refusal over an unbuilt native plugin by building it, and it recognizes
    /// that refusal by its variant.
    pub(in crate::app) fn apply(
        &self,
        window: &MainWindow,
        floating_windows: &FloatingWindows,
        action: PlayAction,
    ) -> Result<PlayStatus, PlayActionError> {
        match action {
            PlayAction::Enter => {
                if !self.session.borrow().play_session_state().can_enter() {
                    return Err(PlayError::backend("play session is already active").into());
                }
                self.enter(window, floating_windows)?;
            }
            PlayAction::Stop => {
                if self.session.borrow().play_session_state().can_stop() {
                    self.exit(window, floating_windows)
                        .map_err(PlayError::backend)?;
                } else {
                    self.render.request_viewport(VIEWPORT_SETTLE_FRAME_REQUESTS);
                }
            }
            PlayAction::Pause => {
                self.pause(window, floating_windows)
                    .map_err(PlayError::backend)?;
            }
            PlayAction::Resume => {
                self.resume(window, floating_windows)
                    .map_err(PlayError::backend)?;
            }
            PlayAction::Step => {
                if !self.can_step_once() {
                    return Err(PlayError::backend(
                        "play session must be Paused before it can step",
                    )
                    .into());
                }
                self.step(window, floating_windows, 1)
                    .map_err(PlayError::backend)?;
            }
            PlayAction::State => {}
        }
        Ok(self.status())
    }

    /// Enter through the canonical session command and apply its visible side
    /// effects. The returned command is unchanged, including its message and
    /// refresh hints, so a visible host-route adapter can encode it directly.
    pub(in crate::app) fn enter(
        &self,
        window: &MainWindow,
        floating_windows: &FloatingWindows,
    ) -> Result<EditorCommandResult, PlayActionError> {
        let result = enter_play(window, floating_windows, &self.session, &self.render)?;

        // Entering play visibly steers every entry point to Game View. Stop is
        // deliberately tab-preserving and only refreshes the authoring pixels.
        let mut dock = self.dock.borrow_mut();
        if dock.select_panel(acacia_editor::panels::GAME_VIEW) {
            crate::dock::bind::push_models(&mut dock, window);
            crate::app::dock_actions::report_layout_save(dock.save());
        }
        Ok(result)
    }

    /// Exit through the canonical session command and restore authoring pixels.
    pub(in crate::app) fn exit(
        &self,
        window: &MainWindow,
        floating_windows: &FloatingWindows,
    ) -> Result<EditorCommandResult, String> {
        let result = exit_play(window, floating_windows, &self.session, &self.render)?;
        self.render.request_viewport(VIEWPORT_SETTLE_FRAME_REQUESTS);
        Ok(result)
    }

    pub(in crate::app) fn apply_script_build_result(
        &self,
        window: &MainWindow,
        floating_windows: &FloatingWindows,
        outcome: acacia_editor::project::BuildOutcome,
    ) -> EditorCommandResult {
        let result = acacia_editor_host::script_build::apply_script_build(
            &mut self.session.borrow_mut(),
            outcome,
            |session| {
                let result = acacia_editor_host::play_runtime::exit_play(
                    session,
                    || self.render.clear_timeline_scrub(),
                    |world| self.render.restore_play_world(world),
                );
                if result.is_ok() {
                    self.render.request_viewport(VIEWPORT_SETTLE_FRAME_REQUESTS);
                }
                result
            },
        );
        sync_play_session_state(
            window,
            floating_windows,
            self.session.borrow().play_session_state(),
        );
        result
    }

    /// Pause through the canonical session command and project the new chrome.
    pub(in crate::app) fn pause(
        &self,
        window: &MainWindow,
        floating_windows: &FloatingWindows,
    ) -> Result<EditorCommandResult, String> {
        let result = self.session.borrow_mut().pause_play_mode();
        sync_play_session_state(
            window,
            floating_windows,
            self.session.borrow().play_session_state(),
        );
        result
    }

    pub(in crate::app) fn resume(
        &self,
        window: &MainWindow,
        floating_windows: &FloatingWindows,
    ) -> Result<EditorCommandResult, String> {
        let result = self.session.borrow_mut().resume_play_mode();
        sync_play_session_state(
            window,
            floating_windows,
            self.session.borrow().play_session_state(),
        );
        result
    }

    /// Step one or more frames through the canonical session command, then
    /// project the resulting runtime snapshot onto both visible play surfaces.
    /// Unlike the toolbar/live adapters, this accepts both Playing and Paused,
    /// matching `EditorApplication.StepFrame` exactly.
    pub(in crate::app) fn step(
        &self,
        window: &MainWindow,
        floating_windows: &FloatingWindows,
        frames: u32,
    ) -> Result<EditorCommandResult, String> {
        let scale = window.window().scale_factor();
        let (world_width_logical, world_height_logical) =
            viewport_size_from_surfaces(window, floating_windows);
        let (play_width_logical, play_height_logical) =
            game_view_size_from_surfaces(window, floating_windows);
        let world_surface =
            ViewportSurfaceMetrics::from_logical(world_width_logical, world_height_logical, scale);
        let play_surface =
            ViewportSurfaceMetrics::from_logical(play_width_logical, play_height_logical, scale);
        let game_view = window.global::<GameViewContract>();
        let play_render_surface = game_view_render_metrics_with_fallback(
            play_surface,
            world_surface,
            game_view.get_game_view_profile_index(),
            scale,
        );

        let viewport_size = play_render_surface.map(|surface| surface.size());
        let stepped = self
            .session
            .borrow_mut()
            .step_play_frame(frames.max(1), viewport_size);
        sync_play_session_state(
            window,
            floating_windows,
            self.session.borrow().play_session_state(),
        );
        let (result, frame) = stepped?;
        self.render.apply_play_snapshot(&frame)?;
        Ok(result)
    }
}
