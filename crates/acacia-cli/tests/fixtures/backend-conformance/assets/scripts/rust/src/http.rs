//! The HTTP service the conformance clients and probes talk to. HTTP servers are a C# API, so a
//! server whose scripts are all Rust answers with the standard library: one request per connection,
//! on a thread of its own.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc,
    },
    time::Duration,
};

use super::tickets::{with_cors, Tickets};

const MAX_HEADER_BYTES: u64 = 16 * 1024;
const MAX_BODY_BYTES: usize = 64 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: String,
}

impl Response {
    pub fn new(status: u16, body: impl Into<String>) -> Self {
        Self { status, headers: Vec::new(), body: body.into() }
    }

    pub fn json(body: impl Into<String>) -> Self {
        let mut response = Self::new(200, body);
        response.headers.push(("content-type", "application/json; charset=utf-8".into()));
        response
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(header, _)| *header == name).map(|(_, value)| value.as_str())
    }
}

/// What the game thread and the service share.
#[derive(Default)]
pub struct State {
    ready: AtomicBool,
    ticks: AtomicU32,
}

impl State {
    pub fn set_ticks(&self, ticks: u32) {
        self.ticks.store(ticks, Ordering::Relaxed);
    }
}

pub fn start(address: &str, tickets: Tickets, origins: String) -> Arc<State> {
    let listener = TcpListener::bind(address).expect("HTTP listener");
    let state = Arc::new(State::default());
    let shared = state.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = serve(stream, &shared, &tickets, &origins);
        }
    });
    state
}

fn serve(stream: TcpStream, state: &State, tickets: &Tickets, origins: &str) -> std::io::Result<()> {
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut head = (&mut reader).take(MAX_HEADER_BYTES);
    let mut request_line = String::new();
    head.read_line(&mut request_line)?;
    let (mut length, mut origin) = (0, None);
    loop {
        let mut line = String::new();
        if head.read_line(&mut line)? == 0 {
            return Ok(());
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        match line.split_once(':') {
            Some((name, value)) if name.eq_ignore_ascii_case("content-length") => {
                length = value.trim().parse().unwrap_or(usize::MAX);
            }
            Some((name, value)) if name.eq_ignore_ascii_case("origin") => origin = Some(value.trim().to_owned()),
            _ => {}
        }
    }
    let mut parts = request_line.split_whitespace();
    let (method, target) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    let path = target.split_once('?').map_or(target, |(path, _)| path);
    let mut response = if length > MAX_BODY_BYTES {
        Response::new(413, "")
    } else {
        let mut body = vec![0; length];
        reader.read_exact(&mut body)?;
        answer(method, path, &body, state, tickets)
    };
    if path == "/ticket" {
        response = with_cors(response, origin.as_deref(), origins);
    }
    write_response(stream, &response)
}

fn answer(method: &str, path: &str, body: &[u8], state: &State, tickets: &Tickets) -> Response {
    match (method, path) {
        ("GET", "/health/live") => Response::new(200, ""),
        ("GET", "/health/ready") if state.ready.load(Ordering::Acquire) => Response::new(200, ""),
        ("GET", "/health/ready") => Response::new(503, ""),
        ("POST", "/control/ready") => {
            state.ready.store(true, Ordering::Release);
            Response::new(202, "")
        }
        ("GET", "/native-state") => {
            Response::json(format!("{{\"ticks\":{}}}", state.ticks.load(Ordering::Relaxed)))
        }
        ("OPTIONS", "/ticket") => Response::new(204, ""),
        ("POST", "/ticket") => tickets.issue(body),
        _ => Response::new(404, ""),
    }
}

fn write_response(mut stream: TcpStream, response: &Response) -> std::io::Result<()> {
    let mut head = format!("HTTP/1.1 {} -\r\nconnection: close\r\n", response.status);
    if response.status != 204 {
        head.push_str(&format!("content-length: {}\r\n", response.body.len()));
    }
    for (name, value) in &response.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(response.body.as_bytes())
}
