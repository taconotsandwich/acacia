use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use acacia_editor::protocol;
use acacia_editor_host::control;
use slint::ComponentHandle;

use crate::{EditorActions, MainWindow};

use super::live_control::{control_dispatch_on_ui, LiveDispatcher};

const UI_RESPONSE_TIMEOUT: Duration = Duration::from_secs(10);
const SHUTDOWN_POLL_INTERVAL: Duration = Duration::from_millis(25);

pub(super) struct LiveEndpoint {
    window: slint::Weak<MainWindow>,
    dispatcher: Option<Rc<LiveDispatcher>>,
    transport: Option<control::ControlGuard>,
}

impl LiveEndpoint {
    pub(super) fn start(window: &MainWindow, dispatcher: LiveDispatcher) -> Self {
        let weak_window = window.as_weak();
        let Some(socket_path) = socket_path_from_env() else {
            return Self::disabled(weak_window);
        };

        let dispatcher = Rc::new(dispatcher);
        install_ui_dispatch(window, &dispatcher);

        let handler_window = weak_window.clone();
        let handler = move |line: &str, stop: &AtomicBool| {
            dispatch_from_transport(&handler_window, line, stop)
        };
        match control::spawn(socket_path.clone(), handler) {
            Ok(transport) => {
                eprintln!(
                    "acacia-editor-shell: live control server listening on {}",
                    socket_path.display()
                );
                Self {
                    window: weak_window,
                    dispatcher: Some(dispatcher),
                    transport: Some(transport),
                }
            }
            Err(err) => {
                clear_ui_dispatch(window);
                eprintln!(
                    "acacia-editor-shell: failed to start live control server on {}: {err}",
                    socket_path.display()
                );
                Self::disabled(weak_window)
            }
        }
    }

    fn disabled(window: slint::Weak<MainWindow>) -> Self {
        Self {
            window,
            dispatcher: None,
            transport: None,
        }
    }
}

impl Drop for LiveEndpoint {
    fn drop(&mut self) {
        drop(self.transport.take());
        if self.dispatcher.is_some() {
            if let Some(window) = self.window.upgrade() {
                clear_ui_dispatch(&window);
            }
        }
        drop(self.dispatcher.take());
    }
}

fn socket_path_from_env() -> Option<PathBuf> {
    std::env::var_os("ACACIA_EDITOR_SHELL_SERVE")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn install_ui_dispatch(window: &MainWindow, dispatcher: &Rc<LiveDispatcher>) {
    let weak_window = window.as_weak();
    let weak_dispatcher = Rc::downgrade(dispatcher);
    window
        .global::<EditorActions>()
        .on_dispatch_live_control(move |line| {
            let Some(window) = weak_window.upgrade() else {
                return protocol::session_error_json("editor window is gone").into();
            };
            let Some(dispatcher) = weak_dispatcher.upgrade() else {
                return endpoint_unavailable_response().into();
            };
            control_dispatch_on_ui(&window, &dispatcher, line.as_str()).into()
        });
}

fn clear_ui_dispatch(window: &MainWindow) {
    window
        .global::<EditorActions>()
        .on_dispatch_live_control(|_| endpoint_unavailable_response().into());
}

fn endpoint_unavailable_response() -> String {
    protocol::session_error_json("live control endpoint is not running")
}

fn dispatch_from_transport(
    weak_window: &slint::Weak<MainWindow>,
    line: &str,
    stop: &AtomicBool,
) -> String {
    let line = line.to_owned();
    let weak_window = weak_window.clone();
    let (tx, rx) = std::sync::mpsc::sync_channel::<String>(1);
    let posted = slint::invoke_from_event_loop(move || {
        let reply = match weak_window.upgrade() {
            Some(window) => window
                .global::<EditorActions>()
                .invoke_dispatch_live_control(line.into())
                .to_string(),
            None => protocol::session_error_json("editor window is gone"),
        };
        let _ = tx.send(reply);
    });
    if posted.is_err() {
        return protocol::session_error_json("editor event loop is not running");
    }

    let deadline = Instant::now() + UI_RESPONSE_TIMEOUT;
    loop {
        if stop.load(Ordering::SeqCst) {
            return protocol::session_error_json("editor is shutting down");
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return protocol::session_error_json("editor did not respond in time");
        }
        match rx.recv_timeout(remaining.min(SHUTDOWN_POLL_INTERVAL)) {
            Ok(reply) => return reply,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return protocol::session_error_json("editor event loop disconnected")
            }
        }
    }
}
