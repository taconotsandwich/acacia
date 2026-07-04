use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::project::BuildCancelHandle;
use acacia_editor::service::EditorJobId;
use acacia_editor_runtime::RuntimePlayBackend;
use slint::ComponentHandle;

use crate::dock::bind::DockState;
use crate::viewport_contract::ViewportRenderer;
use crate::{EditorBridge, MainWindow};

use super::super::build_jobs::BuildScriptsCompletion;
use super::super::console::{push_console_error, push_console_info};
use super::super::play_runtime::{enter_play, exit_play, play_error_requires_script_build};
use super::super::play_session::PlaySessionState;
use super::super::script_build::start_build_scripts_job;
use super::super::viewport_surfaces::restore_viewport_authoring_surface;

pub(super) fn wire_play_session_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    project_root: &Rc<PathBuf>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    play_renderer: &Rc<RefCell<ViewportRenderer>>,
    dock: &Rc<RefCell<DockState>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    play_state: &Rc<RefCell<PlaySessionState>>,
    playing: &Rc<RefCell<bool>>,
    paused: &Rc<RefCell<bool>>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
    game_view_frame_requests: &Rc<RefCell<u8>>,
    active_build: &Rc<RefCell<Option<(EditorJobId, BuildCancelHandle)>>>,
    pending_play_after_build: &Rc<RefCell<Option<EditorJobId>>>,
    build_tx: &std::sync::mpsc::Sender<BuildScriptsCompletion>,
) {
    let bridge = window.global::<EditorBridge>();

    bridge.on_enter_play({
        let host = Rc::clone(host);
        let backend = Rc::clone(play_backend);
        let play_state = Rc::clone(play_state);
        let playing = Rc::clone(playing);
        let paused = Rc::clone(paused);
        let renderer = Rc::clone(renderer);
        let play_renderer = Rc::clone(play_renderer);
        let dock = Rc::clone(dock);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        let game_view_frame_requests = Rc::clone(game_view_frame_requests);
        let project_root = Rc::clone(project_root);
        let active_build = Rc::clone(active_build);
        let build_tx = build_tx.clone();
        let pending_play_after_build = Rc::clone(pending_play_after_build);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let result = enter_play(
                &window,
                &host,
                &backend,
                &play_state,
                &playing,
                &paused,
                &renderer,
                &play_renderer,
                &viewport_frame_requests,
                &game_view_frame_requests,
                project_root.as_path(),
            );
            match result {
                Ok(()) => {
                    // Play's clear "you are now in Game View" signal, mirroring
                    // the Unity/Godot convention (finding E17): entering play
                    // was previously silent apart from the toolbar icon swap
                    // and a tiny status-bar label. Stop is tab-preserving (see
                    // `restore_viewport_authoring_surface`); this is the one
                    // place play mode steers the dock.
                    let mut dock = dock.borrow_mut();
                    if dock.select_panel(crate::dock::registry::GAME_VIEW) {
                        dock.push_models(&window);
                        dock.save();
                    }
                }
                Err(err) => {
                    if play_error_requires_script_build(&err) {
                        let (build_result, job_id) =
                            start_build_scripts_job(&window, &host, &active_build, &build_tx);
                        if let Some(job_id) = job_id {
                            *pending_play_after_build.borrow_mut() = Some(job_id);
                            push_console_info(
                                &window,
                                &host,
                                "Play requires compiled scripts; running Build Scripts first."
                                    .to_string(),
                                "play",
                            );
                        } else {
                            push_console_error(
                                &window,
                                &host,
                                format!(
                                    "Play requires compiled scripts, but {}",
                                    build_result.message
                                ),
                                "play",
                            );
                        }
                    } else {
                        push_console_error(&window, &host, err, "play");
                    }
                }
            }
        }
    });

    bridge.on_exit_play({
        let host = Rc::clone(host);
        let backend = Rc::clone(play_backend);
        let play_state = Rc::clone(play_state);
        let playing = Rc::clone(playing);
        let paused = Rc::clone(paused);
        let renderer = Rc::clone(renderer);
        let play_renderer = Rc::clone(play_renderer);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        let game_view_frame_requests = Rc::clone(game_view_frame_requests);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            if let Err(err) = exit_play(
                &window,
                &host,
                &backend,
                &play_state,
                &playing,
                &paused,
                &renderer,
                &play_renderer,
                &viewport_frame_requests,
                &game_view_frame_requests,
            ) {
                push_console_error(&window, &host, err, "play");
            } else {
                restore_viewport_authoring_surface(&viewport_frame_requests);
            }
        }
    });
}
