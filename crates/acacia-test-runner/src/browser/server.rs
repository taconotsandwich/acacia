use std::{
    io::{BufRead, BufReader, ErrorKind, Read, Write},
    net::{Ipv4Addr, Shutdown, TcpListener, TcpStream},
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use acacia_test::TestLog;
use acacia_web_bundle_server::{
    PageConsole, PageConsoleLevel, PageConsoleLine, WebBundleResponse, WebBundleRoutes, WebBundleServer,
    WebBundleServerOptions,
};

use super::error;

const MAX_BYTES: usize = 16 * 1024 * 1024;
/// How long a page's call for the next request waits for one.
const REQUEST_WAIT: Duration = Duration::from_millis(200);
const ANSWER_TIMEOUT: Duration = Duration::from_secs(1);

/// Loads [`BRIDGE`] at the end of the bundle's page.
const BRIDGE_TAG: &str = "<script type=\"module\" src=\"/__acacia_test/bridge.js\"></script>";

/// A session serves one page, whose address names it by no parameter.
const PAGE: &str = "";

/// Hands each request to the worker in the page, and posts back what it answers.
const BRIDGE: &str = include_str!("bridge.js");

/// What the page wrote to its console in a whole session, in order, up to [`MAX_BYTES`] of text.
#[derive(Default)]
struct Console {
    lines: Vec<TestLog>,
    bytes: usize,
    truncated: bool,
}

impl Console {
    fn keep(&mut self, lines: Vec<TestLog>) {
        for line in lines {
            if self.truncated {
                return;
            }
            self.bytes += line.message.len();
            if self.bytes > MAX_BYTES {
                self.truncate();
            } else {
                self.lines.push(line);
            }
        }
    }

    /// Ends the console of the session here, with a warning that says so.
    fn truncate(&mut self) {
        if !std::mem::replace(&mut self.truncated, true) {
            self.lines.push(TestLog {
                frame: 0,
                level: "warning".to_owned(),
                message: "browser console output truncated at 16 MiB".to_owned(),
            });
        }
    }
}

fn test_log(line: PageConsoleLine) -> TestLog {
    let level = match line.level {
        PageConsoleLevel::Info => "info",
        PageConsoleLevel::Warning => "warning",
        PageConsoleLevel::Error | PageConsoleLevel::Failure => "error",
    };
    TestLog {
        frame: 0,
        level: level.to_owned(),
        message: line.message,
    }
}

/// Serves a bundle whose page carries a test session: requests written to the control channel
/// reach the page, and its answers come back as lines on the same channel.
pub(super) struct BrowserServer {
    http: WebBundleServer,
    session: Arc<Session>,
    console: Mutex<Console>,
    control: TcpStream,
}

impl BrowserServer {
    /// Gives the server, the caller's end of the control channel and the page's URL.
    pub(super) fn start(root: &Path) -> Result<(Self, TcpStream, String), String> {
        if !root.join("index.html").is_file() {
            return Err("browser test bundle has no index.html".into());
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(error)?;
        let client = TcpStream::connect(listener.local_addr().map_err(error)?).map_err(error)?;
        let (control, _) = listener.accept().map_err(error)?;
        control.set_read_timeout(Some(REQUEST_WAIT)).map_err(error)?;
        control.set_write_timeout(Some(ANSWER_TIMEOUT)).map_err(error)?;
        let session = Arc::new(Session {
            requests: Mutex::new(Requests {
                channel: BufReader::new(control.try_clone().map_err(error)?),
                pending: Vec::new(),
            }),
            answers: Mutex::new(control.try_clone().map_err(error)?),
            console: PageConsole::new("page", [PAGE.to_owned()]),
            state: Mutex::new(State::Running),
        });
        let options = WebBundleServerOptions {
            index_suffix: [PageConsole::SCRIPT_TAG, BRIDGE_TAG].concat(),
            routes: Some(Arc::clone(&session) as Arc<dyn WebBundleRoutes>),
            ..Default::default()
        };
        let http = WebBundleServer::start(root, options).map_err(error)?;
        let url = http.url();
        let server = Self {
            http,
            session,
            console: Mutex::default(),
            control,
        };
        Ok((server, client, url))
    }

    /// What the page has written to its console since the last call.
    pub(super) fn take_console(&self) -> Vec<TestLog> {
        let written = self.session.console.take(PAGE);
        let mut console = lock(&self.console);
        console.keep(written.lines.into_iter().map(test_log).collect());
        if written.truncated {
            console.truncate();
        }
        std::mem::take(&mut console.lines)
    }

    /// Ends the session and stops the server, whatever the page still holds open. Gives the
    /// failure that ended the session before this did.
    pub(super) fn close(&mut self) -> Result<(), String> {
        let ended = std::mem::replace(&mut *lock(&self.session.state), State::Closed);
        // The server waits for its routes, and this ends the read of one that waits for a request.
        let _ = self.control.shutdown(Shutdown::Both);
        self.http.stop();
        match ended {
            State::Failed(error) => Err(error),
            State::Running | State::Closed => Ok(()),
        }
    }
}
impl Drop for BrowserServer {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

/// Where a session is. Only one that runs can fail.
enum State {
    Running,
    /// Why the control channel cannot be used any more.
    Failed(String),
    Closed,
}

/// What the page's requests share, each on a thread of its own.
struct Session {
    requests: Mutex<Requests>,
    /// Apart from `requests`, so that an answer gets through while the page waits for a request.
    answers: Mutex<TcpStream>,
    console: PageConsole,
    state: Mutex<State>,
}

impl WebBundleRoutes for Session {
    fn answer(&self, method: &str, path: &str, body: &[u8]) -> Option<WebBundleResponse> {
        match (method, path) {
            ("GET", "/__acacia_test/next") => Some(self.next_request()),
            ("POST", "/__acacia_test/answer") => Some(self.pass_answer(body)),
            ("GET", "/__acacia_test/bridge.js") => Some(response(200, "text/javascript", BRIDGE)),
            _ => self.console.answer(method, path, body),
        }
    }
}

impl Session {
    fn next_request(&self) -> WebBundleResponse {
        let mut requests = lock(&self.requests);
        match self.check().and_then(|()| requests.next()) {
            Ok(Some(request)) => response(200, "application/json", request),
            Ok(None) => response(204, "text/plain", ""),
            Err(error) => self.fail(error),
        }
    }

    fn pass_answer(&self, body: &[u8]) -> WebBundleResponse {
        let line = [body, b"\n"].concat();
        let mut answers = lock(&self.answers);
        match self.check().and_then(|()| answers.write_all(&line).map_err(error)) {
            Ok(()) => response(204, "text/plain", ""),
            Err(error) => self.fail(error),
        }
    }

    /// Refuses the control channel once it has failed: a line may have stopped half way on it.
    fn check(&self) -> Result<(), String> {
        match &*lock(&self.state) {
            State::Failed(error) => Err(error.clone()),
            State::Running | State::Closed => Ok(()),
        }
    }

    /// Answers the page's request that met `error`, and ends a running session with it.
    fn fail(&self, error: String) -> WebBundleResponse {
        let mut state = lock(&self.state);
        if matches!(*state, State::Running) {
            *state = State::Failed(error.clone());
        }
        response(500, "text/plain", error)
    }
}

/// The requests the control channel carries, one to a line.
struct Requests {
    channel: BufReader<TcpStream>,
    /// The start of a request whose end has not arrived.
    pending: Vec<u8>,
}

impl Requests {
    /// The next whole request with its newline, or `None` when it is not there in time.
    fn next(&mut self) -> Result<Option<Vec<u8>>, String> {
        let room = MAX_BYTES - self.pending.len();
        let read = (&mut self.channel)
            .take(room as u64)
            .read_until(b'\n', &mut self.pending);
        match read {
            Ok(_) if self.pending.ends_with(b"\n") => Ok(Some(std::mem::take(&mut self.pending))),
            Ok(_) if self.pending.len() == MAX_BYTES => Err("browser test request exceeds 16 MiB".into()),
            Ok(_) => Err("browser test control channel closed".into()),
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }
}

fn response(status: u16, content_type: &'static str, body: impl Into<Vec<u8>>) -> WebBundleResponse {
    WebBundleResponse {
        status,
        content_type,
        body: body.into(),
    }
}

/// A route that panicked while it held `mutex` has failed its own request only.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
#[path = "../tests/browser/server/mod.rs"]
mod tests;
