//! Thin client for the running shell's live-control Unix socket.
//!
//! Sends one NDJSON request line and reads one NDJSON response line, holding a
//! persistent connection and transparently reconnecting once if the editor was
//! restarted between calls. The wire shape is the shared editor session protocol
//! (`{api,arguments}` -> `{value,error,message,refreshHints}`).

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use acacia_editor_protocol::{
    decode_response, encode_request, EditorHostRequest, EditorHostResponse,
};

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

    /// Send `request` and return the editor's parsed response. Reconnects and
    /// retries exactly once if a stale connection fails, so a restarted editor is
    /// recovered without restarting the MCP server.
    pub fn request(&mut self, request: &EditorHostRequest) -> Result<EditorHostResponse, String> {
        let mut last_err = String::new();
        for attempt in 0..2 {
            if self.conn.is_none() {
                match UnixStream::connect(&self.socket_path) {
                    Ok(stream) => self.conn = Some(BufReader::new(stream)),
                    Err(err) => {
                        return Err(format!(
                            "cannot connect to editor control socket {}: {err}",
                            self.socket_path.display()
                        ))
                    }
                }
            }
            match self.try_request(request) {
                Ok(value) => return Ok(value),
                Err(err) => {
                    // Drop the (possibly stale) connection; retry once with a fresh one.
                    self.conn = None;
                    last_err = err;
                    if attempt == 0 {
                        continue;
                    }
                }
            }
        }
        Err(last_err)
    }

    fn try_request(&mut self, request: &EditorHostRequest) -> Result<EditorHostResponse, String> {
        let conn = self.conn.as_mut().ok_or("no live connection")?;
        let mut line = encode_request(request).map_err(|err| err.to_string())?;
        line.push('\n');
        {
            let stream = conn.get_mut();
            stream
                .write_all(line.as_bytes())
                .map_err(|err| err.to_string())?;
            stream.flush().map_err(|err| err.to_string())?;
        }
        let mut response = String::new();
        let read = conn
            .read_line(&mut response)
            .map_err(|err| err.to_string())?;
        if read == 0 {
            return Err("editor closed the control connection".to_string());
        }
        decode_response(response.trim())
            .map_err(|err| format!("invalid response JSON from editor: {err}"))
    }
}
