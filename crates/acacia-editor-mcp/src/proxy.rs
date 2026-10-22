//! Thin client for the running shell's live-control Unix socket.
//!
//! Sends one NDJSON request line and reads one NDJSON response line per
//! exchange. Each call in flight holds a connection of its own, so calls run
//! side by side and a slow one never holds up another: connections that
//! finished cleanly wait in a small pool for the next call, and a call that
//! finds none opens a new one. A failed request is retried once on a fresh
//! connection when that is safe. The wire shape is the shared editor session
//! protocol (`{api,arguments}` -> `{value,error,message,refreshHints}`).
//!
//! The socket is a `tokio::net::UnixStream`, so a call in flight parks the task
//! instead of a thread: the MCP service loop keeps answering pings and
//! notifications while the editor works on a `render_frame`.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use acacia_editor_protocol::{
    decode_response, encode_request,
    routes::{route_spec, RouteKind},
    EditorHostRequest, EditorHostResponse,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

/// Idle connections kept for reuse. More calls than this at once still each
/// get a connection; the extra ones close when their call ends.
const MAX_IDLE_CONNECTIONS: usize = 8;

pub struct ShellProxy {
    socket_path: PathBuf,
    /// The only user whose process this proxy sends requests to.
    user: u32,
    idle: Mutex<Vec<BufReader<UnixStream>>>,
}

impl ShellProxy {
    pub fn new(socket_path: PathBuf) -> Self {
        Self::for_user(socket_path, acacia_paths::runtime::current_user())
    }

    pub(crate) fn for_user(socket_path: PathBuf, user: u32) -> Self {
        Self {
            socket_path,
            user,
            idle: Mutex::new(Vec::new()),
        }
    }

    /// Retry once, on a fresh connection, for queries or failures before any
    /// request bytes were written. A lost mutation reply leaves execution
    /// uncertain and must not cause the edit to be applied twice.
    pub async fn request(&self, request: &EditorHostRequest) -> Result<EditorHostResponse, String> {
        let mut line = encode_request(request).map_err(|err| err.to_string())?;
        line.push('\n');
        let is_query = route_spec(&request.api).is_some_and(|spec| spec.kind == RouteKind::Query);
        let mut last_err = String::new();
        for attempt in 0..2 {
            // An in-flight connection is out of the pool until it finishes
            // cleanly: cancellation drops it, so its late reply cannot be
            // mistaken for another call's reply.
            let pooled = if attempt == 0 { self.take_idle() } else { None };
            let reused = pooled.is_some();
            let mut conn = match pooled {
                Some(conn) => conn,
                None => self.connect().await?,
            };
            let mut submitted = false;
            match Self::exchange(&mut conn, &line, &mut submitted).await {
                Ok(value) => {
                    self.put_idle(conn);
                    return Ok(value);
                }
                Err(err) => {
                    if reused {
                        // A pooled connection that failed most likely outlived
                        // its editor, and so did every other one in the pool.
                        self.clear_idle();
                    }
                    if submitted && !is_query {
                        return Err(format!(
                            "{err}; execution of '{}' is uncertain; request was not replayed",
                            request.api
                        ));
                    }
                    last_err = err;
                }
            }
        }
        Err(last_err)
    }

    async fn connect(&self) -> Result<BufReader<UnixStream>, String> {
        let stream = UnixStream::connect(&self.socket_path)
            .await
            .map_err(|err| {
                format!(
                    "cannot connect to editor control socket {}: {err}",
                    self.socket_path.display()
                )
            })?;
        self.verify_peer(&stream)?;
        Ok(BufReader::new(stream))
    }

    fn take_idle(&self) -> Option<BufReader<UnixStream>> {
        self.idle
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop()
    }

    fn put_idle(&self, conn: BufReader<UnixStream>) {
        let mut idle = self.idle.lock().unwrap_or_else(PoisonError::into_inner);
        if idle.len() < MAX_IDLE_CONNECTIONS {
            idle.push(conn);
        }
    }

    fn clear_idle(&self) {
        self.idle
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    /// Refuse an endpoint another user serves before sending it anything: a
    /// socket at the expected path is no proof that it is this user's editor.
    fn verify_peer(&self, stream: &UnixStream) -> Result<(), String> {
        let peer = stream.peer_cred().map_err(|err| {
            format!(
                "cannot identify the process serving {}: {err}",
                self.socket_path.display()
            )
        })?;
        if peer.uid() != self.user {
            return Err(format!(
                "editor control socket {} is served by another user (uid {}); no request was sent",
                self.socket_path.display(),
                peer.uid()
            ));
        }
        Ok(())
    }

    async fn exchange(
        conn: &mut BufReader<UnixStream>,
        line: &str,
        submitted: &mut bool,
    ) -> Result<EditorHostResponse, String> {
        let mut remaining = line.as_bytes();
        while !remaining.is_empty() {
            let written = conn
                .get_mut()
                .write(remaining)
                .await
                .map_err(|err| err.to_string())?;
            if written == 0 {
                return Err("editor accepted no request bytes".to_string());
            }
            *submitted = true;
            remaining = &remaining[written..];
        }
        let mut response = String::new();
        let read = conn
            .read_line(&mut response)
            .await
            .map_err(|err| err.to_string())?;
        if read == 0 {
            return Err("editor closed the control connection".to_string());
        }
        decode_response(response.trim())
            .map_err(|err| format!("invalid response JSON from editor: {err}"))
    }
}

#[cfg(test)]
#[path = "tests/proxy/mod.rs"]
mod tests;
