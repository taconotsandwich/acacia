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

use std::path::PathBuf;

use acacia_editor_protocol::{
    decode_response, encode_request,
    routes::{route_spec, RouteKind},
    EditorHostRequest, EditorHostResponse,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

pub struct ShellProxy {
    socket_path: PathBuf,
    conn: Option<BufReader<UnixStream>>,
}

impl ShellProxy {
    pub fn new(socket_path: PathBuf) -> Self {
        Self {
            socket_path,
            conn: None,
        }
    }

    /// Reconnect once for queries or failures before any request bytes were
    /// written. A lost mutation reply leaves execution uncertain and must not
    /// cause the edit to be applied twice.
    pub async fn request(
        &mut self,
        request: &EditorHostRequest,
    ) -> Result<EditorHostResponse, String> {
        let mut line = encode_request(request).map_err(|err| err.to_string())?;
        line.push('\n');
        let is_query = route_spec(&request.api).is_some_and(|spec| spec.kind == RouteKind::Query);
        let mut last_err = String::new();
        for attempt in 0..2 {
            // Keep an in-flight connection out of the pool: cancellation drops
            // it, so its late reply cannot be mistaken for the next reply.
            let mut conn = match self.conn.take() {
                Some(conn) => conn,
                None => match UnixStream::connect(&self.socket_path).await {
                    Ok(stream) => BufReader::new(stream),
                    Err(err) => {
                        return Err(format!(
                            "cannot connect to editor control socket {}: {err}",
                            self.socket_path.display()
                        ))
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
                        return Err(format!(
                            "{err}; execution of '{}' is uncertain; request was not replayed",
                            request.api
                        ));
                    }
                    last_err = err;
                    if attempt == 0 {
                        continue;
                    }
                }
            }
        }
        Err(last_err)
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
