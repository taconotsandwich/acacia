use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::project::BuildCancelHandle;
use acacia_editor::service::EditorJobId;
use acacia_editor_runtime::RuntimePlayBackend;

use crate::dock::bind::DockState;
use crate::viewport_contract::ViewportRenderer;
use crate::MainWindow;

use super::build_jobs::BuildScriptsCompletion;
use super::play_session::PlaySessionState;

mod control;
mod session;

pub(super) fn wire_play_actions(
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
    session::wire_play_session_actions(
        window,
        host,
        project_root,
        renderer,
        play_renderer,
        dock,
        play_backend,
        play_state,
        playing,
        paused,
        viewport_frame_requests,
        game_view_frame_requests,
        active_build,
        pending_play_after_build,
        build_tx,
    );
    control::wire_play_control_actions(
        window,
        host,
        renderer,
        play_renderer,
        play_backend,
        play_state,
        playing,
        paused,
        viewport_frame_requests,
        game_view_frame_requests,
    );
}
