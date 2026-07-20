//! Live-editor control server: a Unix-domain-socket transport that lets an
//! external driver (the `acacia-editor-mcp` server, or any NDJSON client) drive
//! the RUNNING shell, so an agent's edits land on the same `EditorSession` the
//! window renders rather than a separate headless host.
//!
//! This module owns only the transport: it binds a `UnixListener` on a background
//! thread and answers each newline-delimited request by calling an injected
//! `handler`. The handler is responsible for marshaling work onto its owner thread
//! and blocking for the reply, so requests serialize naturally.
//! The transport is deliberately Slint-free so it can be unit-tested with a stub
//! handler.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

/// How often a connected-but-idle client is polled so the server stays responsive
/// to a shutdown request (`ControlGuard::drop`) without losing partial input.
const POLL_INTERVAL: Duration = Duration::from_millis(200);

/// Write a response without letting a client that stopped reading pin shutdown.
/// The socket timeout turns a full peer buffer into a periodic stop check while
/// preserving the unwritten suffix across retries.
fn write_response(writer: &mut UnixStream, reply: &[u8], stop: &AtomicBool) -> bool {
    let mut unwritten = reply;
    while !unwritten.is_empty() {
        if stop.load(Ordering::SeqCst) {
            return false;
        }
        match writer.write(unwritten) {
            Ok(0) => return false,
            Ok(written) => unwritten = &unwritten[written..],
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err)
                if err.kind() == std::io::ErrorKind::WouldBlock
                    || err.kind() == std::io::ErrorKind::TimedOut =>
            {
                continue;
            }
            Err(_) => return false,
        }
    }
    !stop.load(Ordering::SeqCst) && writer.flush().is_ok()
}

/// A running control server bound to a Unix socket. Dropping it stops accepting,
/// joins the listener thread, and removes the socket file.
pub struct ControlGuard {
    stop: Arc<AtomicBool>,
    socket_path: PathBuf,
    thread: Option<JoinHandle<()>>,
}

impl Drop for ControlGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Unblock a listener parked in `accept()` with a throwaway self-connect;
        // a connection sits in the backlog until the thread consumes it, so this
        // is reliable even if the thread is momentarily busy serving a client.
        let _ = UnixStream::connect(&self.socket_path);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let _ = std::fs::remove_file(&self.socket_path);
    }
}

/// Bind a control server on `socket_path` and serve NDJSON requests on a
/// background thread, answering each request line with `handler(line)`. A stale
/// socket file from a prior crashed run is removed first.
///
/// The handler runs on the background thread, one line at a time per connection,
/// and is expected to marshal any UI-thread work itself and block for the reply.
pub fn spawn<H>(socket_path: PathBuf, handler: H) -> std::io::Result<ControlGuard>
where
    H: Fn(&str, &AtomicBool) -> String + Send + 'static,
{
    let _ = std::fs::remove_file(&socket_path);
    let listener = UnixListener::bind(&socket_path)?;
    let stop = Arc::new(AtomicBool::new(false));
    let thread = std::thread::Builder::new()
        .name("acacia-editor-control".to_string())
        .spawn({
            let stop = Arc::clone(&stop);
            move || serve(listener, stop, handler)
        })?;
    Ok(ControlGuard {
        stop,
        socket_path,
        thread: Some(thread),
    })
}

/// Accept connections until stopped, handling canonical request lines
/// sequentially to match the synchronous editor host's single in-flight call.
fn serve<H>(listener: UnixListener, stop: Arc<AtomicBool>, handler: H)
where
    H: Fn(&str, &AtomicBool) -> String,
{
    for stream in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        match stream {
            Ok(stream) => handle_connection(stream, &stop, &handler),
            Err(_) => break,
        }
    }
}

/// Read NDJSON request lines from one client until EOF (or shutdown), writing one
/// response line per request. The read is polled on [`POLL_INTERVAL`] so a long-
/// idle client never blocks a shutdown; partial input is preserved across polls.
fn handle_connection<H>(stream: UnixStream, stop: &Arc<AtomicBool>, handler: &H)
where
    H: Fn(&str, &AtomicBool) -> String,
{
    let _ = stream.set_read_timeout(Some(POLL_INTERVAL));
    let mut writer = match stream.try_clone() {
        Ok(writer) => writer,
        Err(_) => return,
    };
    if writer.set_write_timeout(Some(POLL_INTERVAL)).is_err() {
        return;
    }
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    loop {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        match reader.read_line(&mut line) {
            Ok(0) => return, // EOF: client hung up.
            Ok(_) => {
                let request = line.trim();
                if !request.is_empty() {
                    let mut reply = handler(request, stop);
                    reply.push('\n');
                    if !write_response(&mut writer, reply.as_bytes(), stop) {
                        return;
                    }
                }
                line.clear();
            }
            // No complete line within the poll window. `read_line` left any partial
            // bytes accumulated in `line`; keep them and re-check `stop`.
            Err(err)
                if err.kind() == std::io::ErrorKind::WouldBlock
                    || err.kind() == std::io::ErrorKind::TimedOut =>
            {
                continue;
            }
            Err(_) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::path::Path;

    use acacia_editor::host::EditorHost;
    use acacia_editor::protocol::dispatch_session_line;
    use acacia_editor::session::EditorSession;
    use acacia_editor_test_support::{
        run_world_authoring, ObservedNode, WorldAuthoringDriver, WorldAuthoringObservation,
    };
    use serde_json::{json, Value};

    fn round_trip(socket: &PathBuf, request: &str) -> String {
        let mut stream = UnixStream::connect(socket).unwrap();
        stream.write_all(format!("{request}\n").as_bytes()).unwrap();
        stream.flush().unwrap();
        let mut reader = BufReader::new(stream);
        let mut reply = String::new();
        reader.read_line(&mut reply).unwrap();
        reply
    }

    #[test]
    fn serves_ndjson_lines_with_the_injected_handler() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("ctl.sock");
        let guard = spawn(socket.clone(), |line, _stop| format!("echo:{line}")).unwrap();

        assert_eq!(round_trip(&socket, "hello"), "echo:hello\n");
        assert_eq!(round_trip(&socket, "world"), "echo:world\n");

        drop(guard);
        // The socket file is removed on shutdown.
        assert!(!socket.exists());
    }

    #[test]
    fn dispatches_real_editor_commands_over_the_socket() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("editor.sock");
        // Dispatch each request against a fresh pair on the worker thread. Production
        // reaches its single window-bound pair through UI-thread storage instead.
        // This proves the socket framing and shared codec produce correct responses;
        // cross-request persistence is covered by the CLI session test.
        let guard = spawn(socket.clone(), |line, _stop| {
            let host = EditorHost::new();
            let mut session = EditorSession::new();
            dispatch_session_line(&host, &mut session, line).json
        })
        .unwrap();

        // A route that needs no open project: the route catalog self-description.
        let reply = round_trip(
            &socket,
            r#"{"api":"Acacia.Editor.Headless.DescribeRoutes","arguments":{}}"#,
        );
        let value: serde_json::Value = serde_json::from_str(reply.trim()).unwrap();
        assert!(value["error"].is_null(), "unexpected error: {value}");
        assert!(
            !value["value"].is_null(),
            "expected a described route catalog"
        );

        // A malformed line still gets an error reply (never a dropped connection).
        let bad = round_trip(&socket, "not json");
        let bad: serde_json::Value = serde_json::from_str(bad.trim()).unwrap();
        assert_eq!(bad["error"]["kind"], "InvalidArguments");

        drop(guard);
    }

    struct SocketWorldDriver {
        socket: PathBuf,
    }

    impl SocketWorldDriver {
        fn dispatch(&self, api: &str, arguments: Value) -> Result<Value, String> {
            let request = json!({
                "api": api,
                "arguments": arguments,
            });
            let reply = round_trip(&self.socket, &request.to_string());
            let reply =
                serde_json::from_str::<Value>(reply.trim()).map_err(|err| err.to_string())?;
            if reply["error"].is_null() {
                Ok(reply["value"].clone())
            } else {
                Err(reply["error"].to_string())
            }
        }
    }

    impl WorldAuthoringDriver for SocketWorldDriver {
        type Error = String;

        fn create_project(&mut self, path: &Path) -> Result<(), Self::Error> {
            self.dispatch(
                "Acacia.Editor.Launcher.Launcher.CreateProject",
                json!({ "path": path.display().to_string() }),
            )
            .map(|_| ())
        }

        fn create_top_level_general_node(&mut self, name: &str) -> Result<String, Self::Error> {
            self.dispatch(
                "Acacia.Editor.World.WorldNodes.CreateNode",
                json!({ "options": { "name": name, "dimension": "general" } }),
            )?
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| "CreateNode did not return a node id".to_string())
        }

        fn select_node(&mut self, node_id: &str) -> Result<(), Self::Error> {
            self.dispatch(
                "Acacia.Editor.World.Selection.Set",
                json!({ "node": node_id }),
            )
            .map(|_| ())
        }

        fn rename_node(&mut self, node_id: &str, name: &str) -> Result<(), Self::Error> {
            self.dispatch(
                "Acacia.Editor.World.WorldNodes.Rename",
                json!({ "node": node_id, "name": name }),
            )
            .map(|_| ())
        }

        fn set_node_enabled(&mut self, node_id: &str, enabled: bool) -> Result<(), Self::Error> {
            self.dispatch(
                "Acacia.Editor.World.WorldNodes.SetEnabled",
                json!({ "node": node_id, "enabled": enabled }),
            )
            .map(|_| ())
        }

        fn node(&mut self, node_id: &str) -> Result<ObservedNode, Self::Error> {
            let node = self.dispatch(
                "Acacia.Editor.World.WorldNodes.GetNode",
                json!({ "node": node_id }),
            )?;
            Ok(ObservedNode {
                id: required_string(&node, "node")?,
                name: required_string(&node, "name")?,
                parent: node
                    .get("parent")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                enabled: node
                    .get("isActive")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| "GetNode did not return isActive".to_string())?,
            })
        }

        fn active_node(&mut self) -> Result<Option<String>, Self::Error> {
            Ok(self
                .dispatch("Acacia.Editor.World.Selection.Active", json!({}))?
                .as_str()
                .map(str::to_string))
        }

        fn selected_nodes(&mut self) -> Result<Vec<String>, Self::Error> {
            self.dispatch("Acacia.Editor.World.Selection.Nodes", json!({}))?
                .as_array()
                .ok_or_else(|| "Selection.Nodes did not return a list".to_string())?
                .iter()
                .map(|node| {
                    node.as_str()
                        .map(str::to_string)
                        .ok_or_else(|| "Selection.Nodes contained a non-string".to_string())
                })
                .collect()
        }
    }

    fn required_string(value: &Value, name: &str) -> Result<String, String> {
        value
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| format!("GetNode did not return {name}"))
    }

    #[test]
    fn control_socket_matches_world_authoring_semantics() {
        thread_local! {
            static EDITOR: RefCell<(EditorHost, EditorSession)> =
                RefCell::new((EditorHost::new(), EditorSession::new()));
        }

        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("parity.sock");
        let guard = spawn(socket.clone(), |line, _stop| {
            EDITOR.with(|editor| {
                let mut editor = editor.borrow_mut();
                let (host, session) = &mut *editor;
                dispatch_session_line(host, session, line).json
            })
        })
        .unwrap();
        let mut driver = SocketWorldDriver { socket };

        let observation = run_world_authoring(&mut driver, &dir.path().join("project")).unwrap();

        assert_eq!(observation, WorldAuthoringObservation::expected());
        drop(guard);
    }

    #[test]
    fn dropping_guard_cancels_an_in_flight_handler_promptly() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("cancel.sock");
        let entered = Arc::new(AtomicBool::new(false));
        let guard = spawn(socket.clone(), {
            let entered = Arc::clone(&entered);
            move |_line, stop| {
                entered.store(true, Ordering::SeqCst);
                while !stop.load(Ordering::SeqCst) {
                    std::thread::park_timeout(Duration::from_millis(5));
                }
                "cancelled".to_string()
            }
        })
        .unwrap();
        let client = std::thread::spawn({
            let socket = socket.clone();
            move || round_trip(&socket, "wait")
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(1);
        while !entered.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert!(entered.load(Ordering::SeqCst));

        let started = std::time::Instant::now();
        drop(guard);
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "shutdown waited {:?}",
            started.elapsed()
        );
        assert_eq!(client.join().unwrap(), "");
    }

    #[test]
    fn dropping_guard_cancels_a_response_to_a_non_reading_client() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("non-reading.sock");
        let entered = Arc::new(AtomicBool::new(false));
        let guard = spawn(socket.clone(), {
            let entered = Arc::clone(&entered);
            move |_line, _stop| {
                let reply = "x".repeat(8 * 1024 * 1024);
                entered.store(true, Ordering::SeqCst);
                reply
            }
        })
        .unwrap();
        let mut client = UnixStream::connect(&socket).unwrap();
        client.write_all(b"fill\n").unwrap();
        client.flush().unwrap();

        let deadline = std::time::Instant::now() + Duration::from_secs(1);
        while !entered.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert!(entered.load(Ordering::SeqCst));
        std::thread::sleep(Duration::from_millis(50));

        let (dropped_tx, dropped_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            drop(guard);
            let _ = dropped_tx.send(());
        });
        dropped_rx
            .recv_timeout(Duration::from_millis(500))
            .expect("shutdown stayed blocked on a non-reading client");
        assert!(!socket.exists());
    }
}
