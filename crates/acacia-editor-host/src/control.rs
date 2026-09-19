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

pub mod dispatch;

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
#[path = "tests/control/mod.rs"]
mod tests;
