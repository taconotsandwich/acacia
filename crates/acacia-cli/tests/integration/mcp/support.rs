use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use acacia_editor_protocol::routes::api;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::task::JoinHandle;
use tokio::time::timeout;

pub const DEADLINE: Duration = Duration::from_secs(30);
pub const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=";

pub struct EditorSocket {
    task: JoinHandle<()>,
    connections: Arc<AtomicUsize>,
}

impl EditorSocket {
    /// An editor with no project open.
    pub fn start(path: &Path) -> Self {
        Self::serve(path, None)
    }

    pub fn start_on_project(path: &Path, project: &Path) -> Self {
        Self::serve(path, Some(project.to_path_buf()))
    }

    fn serve(path: &Path, project: Option<PathBuf>) -> Self {
        let listener = UnixListener::bind(path).unwrap();
        let connections = Arc::new(AtomicUsize::new(0));
        let observed = connections.clone();
        // Like the editor's control socket, every connection is served on its
        // own, so a connection a client keeps open never holds up another.
        // The connections belong to the accept task: stopping it closes them
        // all, which is what a client sees of an editor that exits.
        let task = tokio::spawn(async move {
            let mut served = tokio::task::JoinSet::new();
            let identity = format!(
                "session-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            );
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let connection = observed.fetch_add(1, Ordering::SeqCst) + 1;
                served.spawn(serve_connection(stream, connection, identity.clone(), project.clone()));
            }
        });
        Self { task, connections }
    }

    pub fn connection_count(&self) -> usize {
        self.connections.load(Ordering::SeqCst)
    }
}

impl Drop for EditorSocket {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Answer one connection's requests until its client hangs up.
async fn serve_connection(
    stream: tokio::net::UnixStream,
    connection: usize,
    identity: String,
    project: Option<PathBuf>,
) {
    let mut stream = BufReader::new(stream);
    let mut line = String::new();
    loop {
        line.clear();
        if stream.read_line(&mut line).await.unwrap() == 0 {
            break;
        }
        let request: Value = serde_json::from_str(&line).unwrap();
        let value = if request["arguments"]["operation"] == api::EDITOR_SESSION_STATUS {
            json!({ "result": { "value": { "mode": "live", "session": identity, "project": project } } })
        } else if request["arguments"]["operation"] == "fixture.async" {
            json!({"jobId":"fixture:1","status":"queued","cancellationRequested":false})
        } else if request["api"] == "observe" && request["arguments"]["jobId"] == "fixture:1" {
            json!({"events":[],"cursor":"fixture:2","gap":false,"job":{"jobId":"fixture:1","status":"succeeded","cancellationRequested":false,"result":{"value":{"pngBase64":PNG}}}})
        } else if let Some(status) = request["arguments"]["jobId"]
            .as_str()
            .and_then(|id| id.strip_prefix("fixture:"))
            .filter(|_| request["api"] == "observe")
        {
            json!({"events":[],"cursor":"fixture:3","gap":false,"job":{"jobId":request["arguments"]["jobId"],"status":status,"cancellationRequested":false,"result":{"error":{"code":"fixture","message":"Expected failure"}}}})
        } else if request["arguments"]["operation"] == api::EDITOR_SESSION_VIEWPORT_RENDER_FRAME {
            json!({ "width": 1, "height": 1, "pngBase64": PNG })
        } else {
            json!({ "request": request, "connection": connection })
        };
        let reply = json!({
            "value": value, "error": null, "message": "", "refreshHints": []
        });
        stream
            .get_mut()
            .write_all(format!("{reply}\n").as_bytes())
            .await
            .unwrap();
    }
}

pub struct McpProcess {
    pub child: Child,
}

impl McpProcess {
    pub fn start(socket: &Path, options: &[&str]) -> Self {
        Self::start_with_token(socket, options, None)
    }

    /// [`Self::start`] with `ACACIA_EDITOR_MCP_HTTP_TOKEN` set to `token`.
    pub fn start_with_token(socket: &Path, options: &[&str], token: Option<&str>) -> Self {
        Self::start_with_tokens(socket, options, token, None)
    }

    /// [`Self::start_with_token`], with `ACACIA_EDITOR_MCP_HTTP_READ_TOKEN` too.
    pub fn start_with_tokens(socket: &Path, options: &[&str], token: Option<&str>, read_token: Option<&str>) -> Self {
        let mut command = Self::command();
        command.arg("--socket").arg(socket).args(options);
        if let Some(token) = token {
            command.env("ACACIA_EDITOR_MCP_HTTP_TOKEN", token);
        }
        if let Some(token) = read_token {
            command.env("ACACIA_EDITOR_MCP_HTTP_READ_TOKEN", token);
        }
        Self {
            child: command.spawn().unwrap(),
        }
    }

    /// `acacia mcp` with piped stdio and none of its environment variables.
    pub fn command() -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_acacia"));
        command
            .arg("mcp")
            .env_remove("ACACIA_EDITOR_MCP_PROJECT")
            .env_remove("ACACIA_EDITOR_MCP_SOCKET")
            .env_remove("ACACIA_EDITOR_MCP_HTTP")
            .env_remove("ACACIA_EDITOR_MCP_HTTP_TOKEN")
            .env_remove("ACACIA_EDITOR_MCP_HTTP_READ_TOKEN")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        command
    }

    pub async fn http(socket: &Path) -> (Self, String) {
        let mut process = Self::start(socket, &["--http=127.0.0.1:0"]);
        let mut stderr = BufReader::new(process.child.stderr.take().unwrap());
        let mut line = String::new();
        timeout(DEADLINE, stderr.read_line(&mut line))
            .await
            .expect("HTTP process did not announce its bound address")
            .unwrap();
        let uri = line
            .trim()
            .strip_prefix("acacia-editor-mcp: serving MCP on ")
            .unwrap_or_else(|| panic!("unexpected HTTP startup output: {line}"))
            .to_owned();
        (process, uri)
    }

    pub async fn stop(mut self) {
        timeout(DEADLINE, self.child.kill())
            .await
            .expect("MCP process did not stop")
            .unwrap();
    }
}

pub struct StdioClient {
    process: McpProcess,
    reader: BufReader<ChildStdout>,
    writer: Option<ChildStdin>,
    next_id: u64,
}

impl StdioClient {
    pub async fn connect(socket: &Path) -> Self {
        Self::connect_with_options(socket, &[]).await
    }

    pub async fn connect_with_options(socket: &Path, options: &[&str]) -> Self {
        Self::over(McpProcess::start(socket, options)).await
    }

    /// The client of an already started stdio server.
    pub async fn over(mut process: McpProcess) -> Self {
        let reader = BufReader::new(process.child.stdout.take().unwrap());
        let writer = process.child.stdin.take();
        let mut client = Self {
            process,
            reader,
            writer,
            next_id: 0,
        };
        let initialized = client
            .request(
                "initialize",
                json!({
                    "protocolVersion": "2025-06-18", "capabilities": {},
                    "clientInfo": { "name": "process-test", "version": "0" }
                }),
            )
            .await;
        assert_eq!(initialized["result"]["serverInfo"]["name"], "acacia-editor-mcp");
        client
            .send(json!({
                "jsonrpc": "2.0", "method": "notifications/initialized"
            }))
            .await;
        client
    }

    pub async fn send(&mut self, message: Value) {
        timeout(
            DEADLINE,
            self.writer
                .as_mut()
                .unwrap()
                .write_all(format!("{message}\n").as_bytes()),
        )
        .await
        .expect("MCP process stopped reading stdin")
        .unwrap();
    }

    pub async fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        self.send(json!({
            "jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params
        }))
        .await;
        let mut line = String::new();
        let read = timeout(DEADLINE, self.reader.read_line(&mut line))
            .await
            .expect("MCP process did not reply on stdout")
            .unwrap();
        assert!(read > 0, "MCP process closed stdout");
        let response: Value = serde_json::from_str(&line)
            .unwrap_or_else(|err| panic!("stdout must contain only JSON-RPC: {err}: {line}"));
        assert_eq!(response["id"], self.next_id);
        response
    }

    pub async fn shutdown(mut self) {
        drop(self.writer.take());
        let status = timeout(DEADLINE, self.process.child.wait())
            .await
            .expect("stdio process did not exit after stdin EOF")
            .unwrap();
        assert!(status.success(), "{status}");
    }
}

pub fn tool_value(result: &Value) -> Value {
    assert_eq!(result["isError"], false, "{result}");
    let text = result["content"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|block| block["text"].as_str())
        .unwrap();
    serde_json::from_str::<Value>(text).unwrap()
}
