//! Live-editor control server: a Unix-domain-socket transport that lets an
//! external driver (the `acacia-editor-mcp` server, or any NDJSON client) drive
//! the RUNNING shell, so an agent's edits land on the same `EditorService` the
//! window renders rather than a separate headless host.
//!
//! This module owns only the transport: it binds a `UnixListener` on a background
//! thread and answers each newline-delimited request by calling an injected
//! `handler`. The handler (built in `main.rs`) is responsible for marshaling the
//! work onto the Slint UI thread (the editor host is `!Send` and may be touched
//! only there) and blocking for the reply, so requests serialize naturally. The
//! transport is deliberately Slint-free so it can be unit-tested with a stub
//! handler.
//!
//! Opt-in: the server only starts when `ACACIA_EDITOR_SHELL_SERVE=<socket-path>`
//! is set. A default launch starts no thread and binds no socket.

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

/// Resolve the opt-in socket path from the environment, or `None` when the live
/// control server is disabled (the default).
pub fn socket_path_from_env() -> Option<PathBuf> {
    std::env::var_os("ACACIA_EDITOR_SHELL_SERVE")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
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
    H: Fn(&str) -> String + Send + 'static,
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

/// Accept connections until stopped, handling each connection's request lines
/// sequentially. Connections are served one at a time (v1 serializes work, which
/// matches the single in-flight request the synchronous editor host expects).
fn serve<H>(listener: UnixListener, stop: Arc<AtomicBool>, handler: H)
where
    H: Fn(&str) -> String,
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
    H: Fn(&str) -> String,
{
    let _ = stream.set_read_timeout(Some(POLL_INTERVAL));
    let mut writer = match stream.try_clone() {
        Ok(writer) => writer,
        Err(_) => return,
    };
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
                    let mut reply = handler(request);
                    reply.push('\n');
                    if writer.write_all(reply.as_bytes()).is_err() || writer.flush().is_err() {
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
        let guard = spawn(socket.clone(), |line| format!("echo:{line}")).unwrap();

        assert_eq!(round_trip(&socket, "hello"), "echo:hello\n");
        assert_eq!(round_trip(&socket, "world"), "echo:world\n");

        drop(guard);
        // The socket file is removed on shutdown.
        assert!(!socket.exists());
    }

    #[test]
    fn dispatches_real_editor_commands_over_the_socket() {
        use acacia_editor::host::EditorHost;
        use acacia_editor::protocol::dispatch_session_line;

        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("editor.sock");
        // Dispatch each request against a fresh host on the worker thread. The host
        // is `!Send` (its play backend box), so it can never be shared across the
        // transport boundary -- exactly why production reaches the single live host
        // via a UI-thread thread-local instead. This proves the socket framing +
        // shared codec produce correct host responses; cross-request persistence of
        // `dispatch_session_line` is covered by the CLI session test.
        let guard = spawn(socket.clone(), |line| {
            let mut host = EditorHost::new();
            dispatch_session_line(&mut host, line).json
        })
        .unwrap();

        // A route that needs no open project: the route catalog self-description.
        let reply = round_trip(
            &socket,
            r#"{"protocolVersion":1,"api":"Acacia.Editor.Headless.DescribeRoutes"}"#,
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
}
