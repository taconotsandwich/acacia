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
//!
//! Every thread of a server sleeps until it has something to do: the listener
//! in `accept`, a connection in its read. Nothing wakes on a timer. Stopping
//! the server shuts each connection's socket down, which ends its read or
//! write, and connects once to its own socket, which ends the accept.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::editor_lock::{EditorEndpoint, EditorPresence};
use crate::session_error_json;

pub mod dispatch;

/// How long the server waits before it tries an accept that failed again.
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);

/// How long a connection past the limit has to take its refusal. The listener
/// thread writes it, so a client that does not read must not hold it up.
const REFUSAL_TIMEOUT: Duration = Duration::from_millis(200);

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

/// Write a response, giving up once the server stops. A client that stopped
/// reading leaves the write waiting: stopping the server shuts the socket
/// down, which ends the wait with an error.
fn write_response(mut writer: &UnixStream, reply: &[u8], stop: &AtomicBool) -> bool {
    let mut unwritten = reply;
    while !unwritten.is_empty() {
        if stop.load(Ordering::SeqCst) {
            return false;
        }
        match writer.write(unwritten) {
            Ok(0) => return false,
            Ok(written) => unwritten = &unwritten[written..],
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return false,
        }
    }
    !stop.load(Ordering::SeqCst) && writer.flush().is_ok()
}

/// What the threads of one server and its guard share.
#[derive(Default)]
struct Shared {
    /// Set when the server stops. A handler reads it to give up early.
    stop: AtomicBool,
    connections: Mutex<Connections>,
}

/// The connections being served, each under an id of its own.
#[derive(Default)]
struct Connections {
    next_id: u64,
    open: HashMap<u64, Connection>,
}

/// A connection being served: its socket, to shut down when the server stops,
/// and the thread that serves it.
struct Connection {
    stream: Arc<UnixStream>,
    thread: JoinHandle<()>,
}

impl Shared {
    fn connections(&self) -> MutexGuard<'_, Connections> {
        self.connections.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Start serving `stream` on a thread of its own, unless the server has
    /// stopped or already serves as many connections as it may. The
    /// connection leaves its place to another when it ends.
    fn open<H>(self: &Arc<Self>, stream: UnixStream, limits: ControlLimits, handler: &Arc<H>)
    where
        H: Fn(&str, &AtomicBool) -> String + Send + Sync + 'static,
    {
        let mut connections = self.connections();
        // Stopping sets `stop` and then takes the connections under this
        // lock, so a connection is either among them or never served.
        if self.stop.load(Ordering::SeqCst) {
            return;
        }
        if connections.open.len() >= limits.max_connections {
            drop(connections);
            refuse(&stream, &self.stop, limits.max_connections);
            return;
        }
        let id = connections.next_id;
        connections.next_id += 1;
        let stream = Arc::new(stream);
        let spawned = std::thread::Builder::new()
            .name("acacia-editor-control-connection".to_string())
            .spawn({
                let shared = Arc::clone(self);
                let stream = Arc::clone(&stream);
                let handler = Arc::clone(handler);
                move || {
                    handle_connection(&stream, &shared.stop, limits.max_request_bytes, &*handler);
                    drop(handler);
                    // The socket closes, and the client reads the hang-up,
                    // once the server no longer holds it either.
                    shared.connections().open.remove(&id);
                }
            });
        // A connection no thread could serve is dropped, which the client
        // reads as the editor hanging up.
        if let Ok(thread) = spawned {
            connections.open.insert(id, Connection { stream, thread });
        }
    }

    /// Shut every connection's socket down, which ends its read or its write,
    /// and wait for its thread.
    fn close_connections(&self) {
        let open = std::mem::take(&mut self.connections().open);
        for connection in open.values() {
            // A connection that its client has reset is closed already.
            let _ = connection.stream.shutdown(Shutdown::Both);
        }
        for connection in open.into_values() {
            let _ = connection.thread.join();
        }
    }
}

/// A running control server bound to a Unix socket. Dropping it takes the
/// endpoint out of the editor's record, closes every connection, stops
/// accepting, and removes the socket file.
pub struct ControlGuard {
    shared: Arc<Shared>,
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
        self.shared.stop.store(true, Ordering::SeqCst);
        self.shared.close_connections();
        let owns_socket = std::fs::symlink_metadata(&self.socket_path).is_ok_and(|metadata| {
            metadata.file_type().is_socket() && (metadata.dev(), metadata.ino()) == self.socket_identity
        });
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            // The listener looks at `stop` again only when a connection
            // arrives, and one arrives only through the socket file. Without
            // that connection its thread is not waited for: it has ended
            // already, or something else took the file's place and it stays
            // in `accept`, serving nobody.
            if owns_socket && UnixStream::connect(&self.socket_path).is_ok() {
                let _ = thread.join();
            }
        }
        if owns_socket {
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
    let listener = listen(&socket_path)?;
    let metadata = std::fs::symlink_metadata(&socket_path)?;
    let socket_identity = (metadata.dev(), metadata.ino());
    let shared = Arc::new(Shared::default());
    let thread = std::thread::Builder::new()
        .name("acacia-editor-control".to_string())
        .spawn({
            let shared = Arc::clone(&shared);
            move || {
                serve(
                    move || listener.accept().map(|(stream, _)| stream),
                    &shared,
                    limits,
                    &Arc::new(handler),
                )
            }
        })?;
    Ok(ControlGuard {
        shared,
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
pub fn call(socket_path: &Path, line: &str, timeout: Duration) -> std::io::Result<Option<String>> {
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

/// Bind the socket a server listens on, for its owner alone. Its `accept`
/// waits for a connection.
fn listen(socket_path: &Path) -> std::io::Result<UnixListener> {
    prepare_socket(socket_path)?;
    let listener = UnixListener::bind(socket_path)?;
    std::fs::set_permissions(socket_path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

fn prepare_socket(path: &Path) -> std::io::Result<()> {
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

/// Serve each connection `accept` gives, each on a thread of its own, until
/// the server stops. `accept` waits for a connection, so a server that stops
/// is sent one to look at `stop` again. A failed accept is tried again after
/// `ACCEPT_RETRY_DELAY`, so a moment without descriptors does not end the
/// control server for good.
fn serve<H>(
    mut accept: impl FnMut() -> std::io::Result<UnixStream>,
    shared: &Arc<Shared>,
    limits: ControlLimits,
    handler: &Arc<H>,
) where
    H: Fn(&str, &AtomicBool) -> String + Send + Sync + 'static,
{
    while !shared.stop.load(Ordering::SeqCst) {
        match accept() {
            Ok(stream) => shared.open(stream, limits, handler),
            Err(_) => std::thread::park_timeout(ACCEPT_RETRY_DELAY),
        }
    }
}

/// Answer a connection past the limit with an error and close it. The reply is
/// what the client reads for its first request, which never runs.
fn refuse(stream: &UnixStream, stop: &AtomicBool, max_connections: usize) {
    if stream.set_write_timeout(Some(REFUSAL_TIMEOUT)).is_err() {
        return;
    }
    let mut reply = session_error_json(&format!(
        "the editor control endpoint is already serving {max_connections} connections"
    ));
    reply.push('\n');
    write_response(stream, reply.as_bytes(), stop);
}

/// Read NDJSON request lines from one client until it hangs up or the server
/// stops, writing one response line per request. The read waits for the
/// client, and stopping the server shuts the socket down, which ends it. A
/// line longer than `max_request_bytes` is answered with an error and the
/// connection closed, without reading the rest of it.
fn handle_connection<H>(stream: &UnixStream, stop: &AtomicBool, max_request_bytes: usize, handler: &H)
where
    H: Fn(&str, &AtomicBool) -> String,
{
    let mut reader = BufReader::new(stream);
    let mut line = Vec::new();
    while !stop.load(Ordering::SeqCst) {
        // Room for the request, its newline and one byte more, so an
        // over-long line is told apart from one exactly at the limit.
        let room = (max_request_bytes + 2) as u64;
        match (&mut reader).take(room).read_until(b'\n', &mut line) {
            // The client hung up, or the server shut the socket down.
            Ok(0) | Err(_) => return,
            Ok(_) if line.strip_suffix(b"\n").unwrap_or(&line).len() > max_request_bytes => {
                let mut reply = session_error_json(&format!("the control request exceeds {max_request_bytes} bytes"));
                reply.push('\n');
                write_response(stream, reply.as_bytes(), stop);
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
                    if !write_response(stream, reply.as_bytes(), stop) {
                        return;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/control/mod.rs"]
mod tests;
