//! Live-editor control server: a Unix-domain-socket transport that lets an
//! external driver (the `acacia-editor-mcp` server, or any NDJSON client) drive
//! the RUNNING editor, so an agent's edits land on the same `EditorSession` the
//! window renders rather than a separate headless host.
//!
//! This module owns only the transport: it binds a `UnixListener` on a background
//! thread, serves each connection on a thread of its own, and answers each
//! newline-delimited request by calling an injected `handler`. Requests on one
//! connection are answered in order; connections run side by side, so a slow
//! request on one never holds up another. The handler is responsible for
//! marshaling work onto its owner thread and blocking for the reply.
//! The transport is deliberately UI-free so it can be unit-tested with a stub
//! handler.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::editor_lock::{EditorEndpoint, EditorPresence};
use crate::session_error_json;

pub mod dispatch;

/// How often a connected-but-idle client is polled so the server stays responsive
/// to a shutdown request (`ControlGuard::drop`) without losing partial input.
const POLL_INTERVAL: Duration = Duration::from_millis(200);

/// How long the server waits before it tries an accept that failed again.
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);

/// What one control server accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControlLimits {
    /// Connections served at once. A driver opens one per call it has in
    /// flight; a connection past this is answered with an error and closed.
    pub max_connections: usize,
    /// Longest request line. A longer line is answered with an error and its
    /// connection closed, without the rest of it being read.
    pub max_request_bytes: usize,
}

impl Default for ControlLimits {
    /// Asset bytes travel base64 encoded inside a request, so the line limit
    /// leaves room for large files while bounding what one client can make the
    /// editor buffer.
    fn default() -> Self {
        Self {
            max_connections: 32,
            max_request_bytes: 128 * 1024 * 1024,
        }
    }
}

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
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock || err.kind() == std::io::ErrorKind::TimedOut => {
                continue;
            }
            Err(_) => return false,
        }
    }
    !stop.load(Ordering::SeqCst) && writer.flush().is_ok()
}

/// A running control server bound to a Unix socket. Dropping it takes the
/// endpoint out of the editor's record, stops accepting, joins the listener
/// thread, and removes the socket file.
pub struct ControlGuard {
    stop: Arc<AtomicBool>,
    socket_path: PathBuf,
    socket_identity: (u64, u64),
    thread: Option<JoinHandle<()>>,
    /// The editor whose record names this endpoint.
    presence: Option<EditorPresence>,
}

impl ControlGuard {
    /// Name this endpoint, which answers for `session`, in the record of the
    /// editor `presence` stands for, for as long as the guard lives.
    pub fn announce(&mut self, presence: EditorPresence, session: String) -> std::io::Result<()> {
        let endpoint = EditorEndpoint {
            session,
            socket: std::path::absolute(&self.socket_path)?,
        };
        self.presence.insert(presence).answer_on(Some(endpoint))
    }
}

impl Drop for ControlGuard {
    fn drop(&mut self) {
        if let Some(presence) = self.presence.take()
            && let Err(error) = presence.answer_on(None)
        {
            tracing::warn!(%error, "could not take the control endpoint out of the editor record");
        }
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
        if std::fs::symlink_metadata(&self.socket_path).is_ok_and(|metadata| {
            metadata.file_type().is_socket() && (metadata.dev(), metadata.ino()) == self.socket_identity
        }) {
            let _ = std::fs::remove_file(&self.socket_path);
        }
    }
}

/// Bind a control server on `socket_path` and serve NDJSON requests on
/// background threads, answering each request line with `handler(line)`. A stale
/// socket file from a prior crashed run is removed first.
///
/// The handler runs on the thread serving the connection, one line at a time per
/// connection and concurrently across connections, and is expected to marshal
/// any UI-thread work itself and block for the reply.
pub fn spawn<H>(socket_path: PathBuf, handler: H) -> std::io::Result<ControlGuard>
where
    H: Fn(&str, &AtomicBool) -> String + Send + Sync + 'static,
{
    spawn_with_limits(socket_path, ControlLimits::default(), handler)
}

/// [`spawn`] with limits other than the defaults.
pub fn spawn_with_limits<H>(socket_path: PathBuf, limits: ControlLimits, handler: H) -> std::io::Result<ControlGuard>
where
    H: Fn(&str, &AtomicBool) -> String + Send + Sync + 'static,
{
    prepare_socket(&socket_path)?;
    let listener = UnixListener::bind(&socket_path)?;
    std::fs::set_permissions(&socket_path, std::fs::Permissions::from_mode(0o600))?;
    listener.set_nonblocking(true)?;
    let metadata = std::fs::symlink_metadata(&socket_path)?;
    let socket_identity = (metadata.dev(), metadata.ino());
    let stop = Arc::new(AtomicBool::new(false));
    let thread = std::thread::Builder::new()
        .name("acacia-editor-control".to_string())
        .spawn({
            let stop = Arc::clone(&stop);
            move || {
                serve(
                    move || listener.accept().map(|(stream, _)| stream),
                    stop,
                    limits,
                    Arc::new(handler),
                )
            }
        })?;
    Ok(ControlGuard {
        stop,
        socket_path,
        socket_identity,
        thread: Some(thread),
        presence: None,
    })
}

/// Send one request line to the server at `socket_path` and read its reply
/// line. Returns `Ok(None)` when no server listens there: nothing is at the
/// path, it is not a socket, or nobody accepts on it. `timeout` bounds each
/// read and write.
pub fn call(socket_path: &std::path::Path, line: &str, timeout: Duration) -> std::io::Result<Option<String>> {
    match std::fs::symlink_metadata(socket_path) {
        Ok(metadata) if metadata.file_type().is_socket() => {}
        Ok(_) => return Ok(None),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    }
    let mut stream = match UnixStream::connect(socket_path) {
        Ok(stream) => stream,
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound
                    | std::io::ErrorKind::ConnectionRefused
                    | std::io::ErrorKind::ConnectionReset
            ) =>
        {
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    writeln!(stream, "{line}")?;
    stream.flush()?;
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply)?;
    Ok(Some(reply))
}

fn prepare_socket(path: &std::path::Path) -> std::io::Result<()> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if !metadata.file_type().is_socket() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "control endpoint path is not a socket",
        ));
    }
    match UnixStream::connect(path) {
        Ok(_) => Err(std::io::Error::new(
            std::io::ErrorKind::AddrInUse,
            "control endpoint is already running",
        )),
        Err(error) if error.kind() == std::io::ErrorKind::ConnectionRefused => std::fs::remove_file(path),
        Err(error) => Err(error),
    }
}

/// Serve each connection `accept` gives until stopped, each on a thread of its
/// own, and join them all before returning. A failed accept is tried again
/// after `ACCEPT_RETRY_DELAY`, so a moment without descriptors does not end the
/// control server for good.
fn serve<H>(
    mut accept: impl FnMut() -> std::io::Result<UnixStream>,
    stop: Arc<AtomicBool>,
    limits: ControlLimits,
    handler: Arc<H>,
) where
    H: Fn(&str, &AtomicBool) -> String + Send + Sync + 'static,
{
    let mut connections: Vec<JoinHandle<()>> = Vec::new();
    while !stop.load(Ordering::SeqCst) {
        match accept() {
            Ok(stream) => {
                connections.retain(|connection| !connection.is_finished());
                if connections.len() >= limits.max_connections {
                    refuse(stream, &stop, limits.max_connections);
                    continue;
                }
                if stream.set_nonblocking(false).is_err() {
                    continue;
                }
                let spawned = std::thread::Builder::new()
                    .name("acacia-editor-control-connection".to_string())
                    .spawn({
                        let stop = Arc::clone(&stop);
                        let handler = Arc::clone(&handler);
                        move || handle_connection(stream, &stop, limits.max_request_bytes, &*handler)
                    });
                // A connection no thread could serve is dropped, which the
                // client reads as the editor hanging up.
                if let Ok(connection) = spawned {
                    connections.push(connection);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::park_timeout(POLL_INTERVAL);
            }
            Err(_) => std::thread::park_timeout(ACCEPT_RETRY_DELAY),
        }
    }
    // Each connection sees `stop` within one poll interval, or its client's
    // hang-up, whichever comes first.
    for connection in connections {
        let _ = connection.join();
    }
}

/// Answer a connection past the limit with an error and close it. The reply is
/// what the client reads for its first request, which never runs.
fn refuse(mut stream: UnixStream, stop: &AtomicBool, max_connections: usize) {
    if stream.set_nonblocking(false).is_err() || stream.set_write_timeout(Some(POLL_INTERVAL)).is_err() {
        return;
    }
    let mut reply = session_error_json(&format!(
        "the editor control endpoint is already serving {max_connections} connections"
    ));
    reply.push('\n');
    write_response(&mut stream, reply.as_bytes(), stop);
}

/// Read NDJSON request lines from one client until EOF (or shutdown), writing one
/// response line per request. The read is polled on [`POLL_INTERVAL`] so a long-
/// idle client never blocks a shutdown; partial input is preserved across polls,
/// as raw bytes, so a character split across two polls arrives whole. A line
/// longer than `max_request_bytes` is answered with an error and the
/// connection closed, without reading the rest of it.
fn handle_connection<H>(stream: UnixStream, stop: &AtomicBool, max_request_bytes: usize, handler: &H)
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
    let mut line = Vec::new();
    loop {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        // Room for the request, its newline and one byte more, so an
        // over-long line is told apart from one exactly at the limit.
        let room = (max_request_bytes + 2 - line.len()) as u64;
        match (&mut reader).take(room).read_until(b'\n', &mut line) {
            Ok(0) => return, // EOF: client hung up.
            Ok(_) if line.strip_suffix(b"\n").unwrap_or(&line).len() > max_request_bytes => {
                let mut reply = session_error_json(&format!("the control request exceeds {max_request_bytes} bytes"));
                reply.push('\n');
                write_response(&mut writer, reply.as_bytes(), stop);
                return;
            }
            // A whole line, or the last bytes before the client hung up.
            Ok(_) => {
                let reply = match std::str::from_utf8(&line) {
                    Ok(request) if request.trim().is_empty() => None,
                    Ok(request) => Some(handler(request.trim(), stop)),
                    Err(_) => Some(session_error_json("the control request is not UTF-8")),
                };
                line.clear();
                if let Some(mut reply) = reply {
                    if reply.len() >= crate::agentic::MAX_MESSAGE_BYTES {
                        reply = session_error_json("Editor response exceeds 16 MiB; narrow the query or output limit");
                    }
                    reply.push('\n');
                    if !write_response(&mut writer, reply.as_bytes(), stop) {
                        return;
                    }
                }
            }
            // No complete line within the poll window. `read_until` left any
            // partial bytes in `line`; keep them and re-check `stop`.
            Err(err)
                if err.kind() == std::io::ErrorKind::WouldBlock
                    || err.kind() == std::io::ErrorKind::TimedOut
                    || err.kind() == std::io::ErrorKind::Interrupted =>
            {
                continue;
            }
            Err(_) => return,
        }
    }
}

#[cfg(test)]
#[path = "tests/control/mod.rs"]
mod tests;
