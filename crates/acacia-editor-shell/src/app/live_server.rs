use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use acacia_editor::host::EditorHost;
use acacia_editor::project::BuildCancelHandle;
use acacia_editor::protocol;
use acacia_editor::service::EditorJobId;
use acacia_editor_runtime::RuntimePlayBackend;
use slint::ComponentHandle;

use crate::control;
use crate::dock::bind::DockState;
#[cfg(feature = "editor-package-acacia-render")]
use crate::viewport::ViewportRenderer;
#[cfg(not(feature = "editor-package-acacia-render"))]
use crate::viewport_base::ViewportRenderer;
use crate::MainWindow;

use super::app_state::{LiveHandles, LIVE};
use super::build_jobs::BuildScriptsCompletion;
use super::live_control::control_dispatch_on_ui;
use super::play_session::PlaySessionState;

pub(super) fn start_live_control_server(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
    play_renderer: &Rc<RefCell<ViewportRenderer>>,
    dock: &Rc<RefCell<DockState>>,
    play_state: &Rc<RefCell<PlaySessionState>>,
    playing: &Rc<RefCell<bool>>,
    paused: &Rc<RefCell<bool>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
    game_view_frame_requests: &Rc<RefCell<u8>>,
    project_root: &Rc<PathBuf>,
    active_build: &Rc<RefCell<Option<(EditorJobId, BuildCancelHandle)>>>,
    build_tx: &std::sync::mpsc::Sender<BuildScriptsCompletion>,
) -> Option<control::ControlGuard> {
    // Optional live-control server: when `ACACIA_EDITOR_SHELL_SERVE=<socket>` is
    // set, expose the RUNNING editor over a Unix socket so an external MCP/agent
    // drives this window live (edits repaint here, not on a separate headless
    // host). Off by default -- a normal launch starts no thread and binds no
    // socket. The guard outlives `run()` so the socket is served for the window's
    // lifetime and removed on exit.
    control::socket_path_from_env().and_then(|socket_path| {
        LIVE.with(|cell| {
            *cell.borrow_mut() = Some(LiveHandles {
                host: Rc::clone(&host),
                renderer: Rc::clone(&renderer),
                play_renderer: Rc::clone(&play_renderer),
                dock: Rc::clone(&dock),
                play_state: Rc::clone(&play_state),
                playing: Rc::clone(&playing),
                paused: Rc::clone(&paused),
                play_backend: Rc::clone(&play_backend),
                viewport_frame_requests: Rc::clone(&viewport_frame_requests),
                game_view_frame_requests: Rc::clone(&game_view_frame_requests),
                project_root: Rc::clone(&project_root),
                active_build: Rc::clone(&active_build),
                build_tx: build_tx.clone(),
            });
        });
        let weak = window.as_weak();
        let handler = move |line: &str| -> String {
            let line = line.to_owned();
            let weak = weak.clone();
            // Buffer of 1 so the posted reply never blocks the UI thread, even if
            // this request already timed out and dropped the receiver.
            let (tx, rx) = std::sync::mpsc::sync_channel::<String>(1);
            let posted = slint::invoke_from_event_loop(move || {
                let reply = match weak.upgrade() {
                    Some(window) => control_dispatch_on_ui(&window, &line),
                    None => protocol::session_error_json("editor window is gone"),
                };
                let _ = tx.send(reply);
            });
            if posted.is_err() {
                return protocol::session_error_json("editor event loop is not running");
            }
            rx.recv_timeout(Duration::from_secs(10))
                .unwrap_or_else(|_| protocol::session_error_json("editor did not respond in time"))
        };
        match control::spawn(socket_path.clone(), handler) {
            Ok(guard) => {
                eprintln!(
                    "acacia-editor-shell: live control server listening on {}",
                    socket_path.display()
                );
                Some(guard)
            }
            Err(err) => {
                eprintln!(
                    "acacia-editor-shell: failed to start live control server on {}: {err}",
                    socket_path.display()
                );
                None
            }
        }
    })
}
