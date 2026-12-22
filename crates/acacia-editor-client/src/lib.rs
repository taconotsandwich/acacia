//! Thin client for the running shell's live-control Unix socket.
//!
//! Sends one NDJSON request line and reads one NDJSON response line, holding a
//! persistent connection and reconnecting once when a failed request can safely
//! be retried. The wire shape is the shared editor session protocol
//! (`{api,arguments}` -> `{value,error,message,refreshHints}`).
//!
//! The socket is a `tokio::net::UnixStream`, so a call in flight parks the task
//! instead of a thread: the MCP service loop keeps answering pings and
//! notifications while the editor works on a `render_frame`.
//!
//! A socket at the expected path is no proof that it is this user's editor, so
//! an endpoint another user serves is refused before it is sent anything.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
mod error;
mod target;
pub use error::EditorClientError;
pub use target::resolve_target;
use target::Target;

use acacia_editor_protocol::{
    decode_response, encode_request, routes::RouteKind, EditorHostRequest, EditorHostResponse,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

pub struct EditorClient {
    socket_path: PathBuf,
    conn: Option<BufReader<UnixStream>>,
    target: Option<Target>,
    identity: std::sync::Arc<std::sync::OnceLock<String>>,
    /// The only user whose process this client sends requests to.
    user: u32,
}

impl EditorClient {
    pub fn new(socket_path: PathBuf) -> Self {
        Self {
            socket_path,
            conn: None,
            target: None,
            identity: Default::default(),
            user: acacia_paths::runtime::current_user(),
        }
    }

    /// A client that stays with the one session it finds behind `socket_path`,
    /// and that session must have `project` open when one is given.
    pub fn targeted(socket_path: PathBuf, project: Option<PathBuf>) -> Self {
        Self {
            target: Some(Target { project }),
            ..Self::new(socket_path)
        }
    }

    /// A separate connection for concurrent observations; in-flight replies are never shared.
    pub fn fork(&self) -> Self {
        Self {
            socket_path: self.socket_path.clone(),
            conn: None,
            target: self.target.clone(),
            identity: self.identity.clone(),
            user: self.user,
        }
    }
    pub fn disconnect(&mut self) {
        self.conn = None;
    }

    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    pub async fn invoke(
        &mut self,
        api: &str,
        arguments: serde_json::Value,
    ) -> Result<EditorHostResponse, EditorClientError> {
        let route = acacia_editor_protocol::routes::agentic_route(api);
        if let Some(target) = self.target.clone() {
            let response = self
                .request(&EditorHostRequest::new(
                    acacia_editor_protocol::routes::api::AGENTIC_SESSION,
                ))
                .await?;
            let value = serde_json::to_value(&response.value).map_err(EditorClientError::Json)?;
            let record: acacia_editor_protocol::agentic::SessionRegistration =
                serde_json::from_value(value).map_err(EditorClientError::Json)?;
            target.validate(&record)?;
            let session = record.session;
            if session.is_empty() {
                return Err(EditorClientError::MissingSessionIdentity);
            }
            let expected = self.identity.get_or_init(|| session.clone());
            if expected != &session {
                return Err(EditorClientError::SessionChanged);
            }
            if route == Some(acacia_editor_protocol::routes::AgenticRoute::Session) {
                return Ok(response);
            }
        }
        if route == Some(acacia_editor_protocol::routes::AgenticRoute::Observe) {
            let mut args: acacia_editor_protocol::agentic::ObserveArguments =
                serde_json::from_value(arguments).map_err(EditorClientError::Json)?;
            let wait = args.wait_ms.take().unwrap_or(0);
            if wait > acacia_editor_protocol::agentic::MAX_OBSERVE_WAIT_MS {
                return Err(EditorClientError::ObserveWaitTooLong {
                    wait_ms: wait,
                    max_wait_ms: acacia_editor_protocol::agentic::MAX_OBSERVE_WAIT_MS,
                });
            }
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(wait);
            loop {
                let request = acacia_editor_protocol::agentic::request(
                    api,
                    serde_json::to_value(&args).map_err(EditorClientError::Json)?,
                )
                .map_err(EditorClientError::Json)?;
                let response = self.request(&request).await?;
                let value = serde_json::to_value(&response.value).map_err(EditorClientError::Json)?;
                if !response.is_success()
                    || acacia_editor_protocol::jobs::JobStatus::of_page(&value)
                        .is_some_and(|status| status.is_terminal())
                    || value["gap"] == true
                    || value["events"].as_array().is_some_and(|events| !events.is_empty())
                    || tokio::time::Instant::now() >= deadline
                {
                    return Ok(response);
                }
                args.cursor = value["cursor"].as_str().map(str::to_owned);
                tokio::time::sleep_until(
                    deadline.min(tokio::time::Instant::now() + std::time::Duration::from_millis(100)),
                )
                .await;
            }
        }
        let request = acacia_editor_protocol::agentic::request(api, arguments).map_err(EditorClientError::Json)?;
        self.request(&request).await
    }

    /// Wait using short observation requests. A dropped connection never
    /// resubmits the invocation; its session-qualified id remains observable.
    pub async fn wait_for_job(&mut self, id: &str) -> Result<EditorHostResponse, EditorClientError> {
        let mut cursor = None::<String>;
        loop {
            let response = self
                .invoke(
                    acacia_editor_protocol::routes::api::AGENTIC_OBSERVE,
                    serde_json::json!({
                        "jobId":id,"cursor":cursor,"topic":"job.completed","waitMs":1000
                    }),
                )
                .await?;
            if !response.is_success() {
                return Ok(response);
            }
            let value = serde_json::to_value(&response.value).map_err(EditorClientError::Json)?;
            let job: acacia_editor_protocol::jobs::Job =
                serde_json::from_value(value["job"].clone()).map_err(EditorClientError::Json)?;
            if job.status.is_terminal() {
                let mut response = EditorHostResponse::success(Some(
                    acacia_editor_protocol::EditorHostValue::from_json(value["job"].clone()),
                ));
                if job.status != acacia_editor_protocol::jobs::JobStatus::Succeeded {
                    response.error = Some(acacia_editor_protocol::EditorHostError {
                        kind: acacia_editor_protocol::EditorHostErrorKind::State,
                        message: format!("Invocation {id} {:?}", job.status),
                    });
                }
                return Ok(response);
            }
            cursor = value["cursor"].as_str().map(str::to_owned);
        }
    }

    /// Reconnect once for queries or failures before any request bytes were
    /// written. A lost mutation reply leaves execution uncertain and must not
    /// cause the edit to be applied twice.
    pub async fn request(&mut self, request: &EditorHostRequest) -> Result<EditorHostResponse, EditorClientError> {
        let Some(route) = acacia_editor_protocol::routes::agentic_route(&request.api) else {
            return Err(EditorClientError::UnsupportedSocketVerb {
                api: request.api.clone(),
            });
        };
        let mut request = request.clone();
        if route != acacia_editor_protocol::routes::AgenticRoute::Session {
            if let Some(target) = &self.target {
                request.target = Some(acacia_editor_protocol::agentic::SessionTarget {
                    session: self
                        .identity
                        .get()
                        .ok_or(EditorClientError::UnverifiedTargetedSession)?
                        .clone(),
                    project: target
                        .project
                        .as_ref()
                        .map(|path| {
                            path.canonicalize()
                                .map_err(|source| EditorClientError::CanonicalizePath {
                                    path: path.clone(),
                                    source,
                                })
                        })
                        .transpose()?,
                });
            }
        }
        let mut line = encode_request(&request).map_err(EditorClientError::Json)?;
        if line.len() > acacia_editor_protocol::agentic::MAX_MESSAGE_BYTES {
            return Err(EditorClientError::RequestTooLarge {
                bytes: line.len(),
                max_bytes: acacia_editor_protocol::agentic::MAX_MESSAGE_BYTES,
            });
        }
        line.push('\n');
        let is_query = acacia_editor_protocol::routes::agentic_route_spec(&request.api)
            .is_some_and(|spec| spec.kind == RouteKind::Query);
        let mut last_err = None;
        for attempt in 0..2 {
            // Keep an in-flight connection out of the pool: cancellation drops
            // it, so its late reply cannot be mistaken for the next reply.
            let mut conn = match self.conn.take() {
                Some(conn) => conn,
                None => match UnixStream::connect(&self.socket_path).await {
                    Ok(stream) => {
                        self.verify_peer(&stream)?;
                        BufReader::new(stream)
                    }
                    Err(source) => {
                        return Err(EditorClientError::Connect {
                            socket: self.socket_path.clone(),
                            source,
                        });
                    }
                },
            };
            let mut submitted = false;
            match Self::exchange(&mut conn, &line, &mut submitted).await {
                Ok(value) => {
                    self.conn = Some(conn);
                    return Ok(value);
                }
                Err(err) => {
                    if submitted && !is_query {
                        return Err(EditorClientError::UncertainMutation {
                            api: request.api,
                            source: Box::new(err),
                        });
                    }
                    last_err = Some(err);
                    if attempt == 0 {
                        continue;
                    }
                }
            }
        }
        Err(last_err.expect("loop runs at least once before returning Err"))
    }

    /// Refuse an endpoint another user serves before sending it anything.
    fn verify_peer(&self, stream: &UnixStream) -> Result<(), EditorClientError> {
        let peer = stream.peer_cred().map_err(|source| EditorClientError::PeerCred {
            socket: self.socket_path.clone(),
            source,
        })?;
        if peer.uid() != self.user {
            return Err(EditorClientError::DifferentUser {
                socket: self.socket_path.clone(),
                uid: peer.uid(),
            });
        }
        Ok(())
    }

    async fn exchange(
        conn: &mut BufReader<UnixStream>,
        line: &str,
        submitted: &mut bool,
    ) -> Result<EditorHostResponse, EditorClientError> {
        let mut remaining = line.as_bytes();
        while !remaining.is_empty() {
            let written = conn
                .get_mut()
                .write(remaining)
                .await
                .map_err(EditorClientError::Write)?;
            if written == 0 {
                return Err(EditorClientError::NoRequestBytesAccepted);
            }
            *submitted = true;
            remaining = &remaining[written..];
        }
        let mut response = String::new();
        let read = conn
            .take(acacia_editor_protocol::agentic::MAX_MESSAGE_BYTES as u64 + 1)
            .read_line(&mut response)
            .await
            .map_err(EditorClientError::Read)?;
        if read == 0 {
            return Err(EditorClientError::ConnectionClosed);
        }
        if response.len() > acacia_editor_protocol::agentic::MAX_MESSAGE_BYTES || !response.ends_with('\n') {
            return Err(EditorClientError::OversizedOrIncompleteResponse);
        }
        decode_response(response.trim()).map_err(EditorClientError::InvalidResponseJson)
    }
}

#[cfg(test)]
#[path = "tests/proxy/mod.rs"]
mod tests;
