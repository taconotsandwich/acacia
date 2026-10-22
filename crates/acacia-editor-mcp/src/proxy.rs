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
//!
//! Without a socket of its own to use, the proxy looks for the editor every
//! time it needs a new connection, so it finds an editor started after it and
//! follows one that restarts.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use acacia_editor_protocol::{
    decode_response, encode_request,
    routes::{api, route_spec, RouteKind},
    EditorHostRequest, EditorHostResponse, EditorHostValue,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

/// Idle connections kept for reuse. More calls than this at once still each
/// get a connection; the extra ones close when their call ends.
const MAX_IDLE_CONNECTIONS: usize = 8;

/// How long an editor found alongside others gets to say which project it has
/// open, for the error that lists them.
const PROJECT_QUERY_TIMEOUT: Duration = Duration::from_secs(2);

/// Which editor tool calls go to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorTarget {
    /// The editor serving the control socket at this path.
    Socket(PathBuf),
    /// The one editor serving a control socket in this runtime directory.
    OnlyEditorIn(PathBuf),
}

impl From<PathBuf> for EditorTarget {
    fn from(socket: PathBuf) -> Self {
        Self::Socket(socket)
    }
}

pub struct ShellProxy {
    target: EditorTarget,
    /// The only user whose process this proxy sends requests to.
    user: u32,
    idle: Mutex<Vec<BufReader<UnixStream>>>,
}

impl ShellProxy {
    pub fn new(target: impl Into<EditorTarget>) -> Self {
        Self::for_user(target, acacia_paths::runtime::current_user())
    }

    pub(crate) fn for_user(target: impl Into<EditorTarget>, user: u32) -> Self {
        Self {
            target: target.into(),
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
        match &self.target {
            EditorTarget::Socket(socket) => self.connect_to(socket).await,
            EditorTarget::OnlyEditorIn(dir) => self.connect_to_only_editor(dir).await,
        }
    }

    async fn connect_to(&self, socket: &Path) -> Result<BufReader<UnixStream>, String> {
        let stream = UnixStream::connect(socket).await.map_err(|err| {
            format!(
                "cannot connect to editor control socket {}: {err}",
                socket.display()
            )
        })?;
        self.verify_peer(socket, &stream)?;
        Ok(BufReader::new(stream))
    }

    /// Connect to the one editor serving a control socket in `dir`. A socket
    /// nobody serves -- one an editor left behind when it exited -- is passed
    /// over. With several editors serving, none is picked: the error names the
    /// project each one has open.
    async fn connect_to_only_editor(&self, dir: &Path) -> Result<BufReader<UnixStream>, String> {
        let sockets = acacia_paths::runtime::editor_control_sockets(dir).map_err(|err| {
            format!(
                "cannot list the editor control sockets in {}: {err}",
                dir.display()
            )
        })?;
        let mut serving = Vec::new();
        for socket in sockets {
            if let Ok(conn) = self.connect_to(&socket).await {
                serving.push((socket, conn));
            }
        }
        if serving.len() == 1 {
            if let Some((_, conn)) = serving.pop() {
                return Ok(conn);
            }
        }
        if serving.is_empty() {
            return Err(format!(
                "no editor is serving a control socket in {}; start one with --serve",
                dir.display()
            ));
        }
        let mut editors = Vec::new();
        for (socket, mut conn) in serving {
            let project = open_project(&mut conn)
                .await
                .unwrap_or_else(|| "an unknown project".to_string());
            editors.push(format!("{project} ({})", socket.display()));
        }
        Err(format!(
            "{} editors are serving: {}; pick one with --project <path> or --socket <path>",
            editors.len(),
            editors.join(", ")
        ))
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
    fn verify_peer(&self, socket: &Path, stream: &UnixStream) -> Result<(), String> {
        let peer = stream.peer_cred().map_err(|err| {
            format!(
                "cannot identify the process serving {}: {err}",
                socket.display()
            )
        })?;
        if peer.uid() != self.user {
            return Err(format!(
                "editor control socket {} is served by another user (uid {}); no request was sent",
                socket.display(),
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

/// The project the editor on `conn` has open, if it says so within
/// [`PROJECT_QUERY_TIMEOUT`].
async fn open_project(conn: &mut BufReader<UnixStream>) -> Option<String> {
    let mut line = encode_request(&EditorHostRequest::new(api::EDITOR_APPLICATION_SESSION)).ok()?;
    line.push('\n');
    let mut submitted = false;
    let response = tokio::time::timeout(
        PROJECT_QUERY_TIMEOUT,
        ShellProxy::exchange(conn, &line, &mut submitted),
    )
    .await
    .ok()?
    .ok()?;
    match response.value? {
        EditorHostValue::Object(fields) => fields
            .get("projectPath")
            .and_then(EditorHostValue::as_str)
            .filter(|project| !project.is_empty())
            .map(str::to_owned),
        _ => None,
    }
}

#[cfg(test)]
#[path = "tests/proxy/mod.rs"]
mod tests;
