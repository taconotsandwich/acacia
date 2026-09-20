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
use std::os::unix::fs::{FileTypeExt, MetadataExt};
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
    socket_identity: (u64, u64),
    thread: Option<JoinHandle<()>>,
}

impl Drop for ControlGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
        if std::fs::symlink_metadata(&self.socket_path).is_ok_and(|metadata| {
            metadata.file_type().is_socket()
                && (metadata.dev(), metadata.ino()) == self.socket_identity
        }) {
            let _ = std::fs::remove_file(&self.socket_path);
        }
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
    prepare_socket(&socket_path)?;
    let listener = UnixListener::bind(&socket_path)?;
    listener.set_nonblocking(true)?;
    let metadata = std::fs::symlink_metadata(&socket_path)?;
    let socket_identity = (metadata.dev(), metadata.ino());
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
        socket_identity,
        thread: Some(thread),
    })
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
        Err(error) if error.kind() == std::io::ErrorKind::ConnectionRefused => {
            std::fs::remove_file(path)
        }
        Err(error) => Err(error),
    }
}

/// Accept connections until stopped, handling canonical request lines
/// sequentially to match the synchronous editor host's single in-flight call.
fn serve<H>(listener: UnixListener, stop: Arc<AtomicBool>, handler: H)
where
    H: Fn(&str, &AtomicBool) -> String,
{
    while !stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                if stream.set_nonblocking(false).is_ok() {
                    handle_connection(stream, &stop, &handler);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::park_timeout(POLL_INTERVAL);
            }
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
