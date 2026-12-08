use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use acacia_build::cmd_build;
use acacia_build::{BuildProfile, ImportRole, TargetPlatform};

use super::web_relay::{PrefixedStream, WebInspectRelay};
use crate::error::RunError as CliError;
use crate::run::RunInspectConfig;

const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;

pub(super) fn run_web(
    project_dir: &Path,
    profile: BuildProfile,
    smoke: Option<Duration>,
    port: Option<u16>,
    open_browser: bool,
    inspect: Option<RunInspectConfig>,
) -> Result<(), CliError> {
    cmd_build(project_dir, profile, TargetPlatform::Web, ImportRole::Client).map_err(CliError::from)?;

    let bundle_dir = project_dir
        .join("builds")
        .join(TargetPlatform::Web.as_str())
        .join(profile.cargo_profile())
        .join("bundle");
    if !bundle_dir.join("index.html").is_file() {
        return Err(CliError::Other(format!(
            "expected a Web bundle at {} but index.html was not found",
            bundle_dir.display()
        )));
    }
    let bundle_dir = bundle_dir.canonicalize()?;
    let listener = TcpListener::bind(("127.0.0.1", port.unwrap_or(0))).map_err(|err| {
        CliError::Other(format!(
            "failed to bind the Web development server on port {}: {err}",
            port.unwrap_or(0)
        ))
    })?;
    let address = listener.local_addr()?;

    let relay = inspect.map(WebInspectRelay::bind).transpose()?;
    let query = relay.as_ref().map_or_else(String::new, |r| r.player_query_suffix());
    let url = format!("http://127.0.0.1:{}/{query}", address.port());

    eprintln!("serving Web bundle: {}", bundle_dir.display());
    if let Some(relay) = &relay {
        eprintln!("{}", relay.endpoint_announcement());
        eprintln!(
            "Web inspect relay WebSocket: ws://127.0.0.1:{}/__acacia/inspect/client",
            address.port()
        );
    }
    eprintln!("Web player URL: {url}");
    if open_browser {
        launch_default_browser(&url)?;
    }

    let result = serve(listener, &bundle_dir, smoke, relay.as_ref());
    if let Some(relay) = relay {
        relay.shutdown();
    }
    result
}

fn serve(
    listener: TcpListener,
    root: &Path,
    smoke: Option<Duration>,
    relay: Option<&Arc<WebInspectRelay>>,
) -> Result<(), CliError> {
    match smoke {
        Some(duration) => {
            listener.set_nonblocking(true)?;
            let deadline = Instant::now() + duration;
            while Instant::now() < deadline {
                match listener.accept() {
                    Ok((stream, _)) => {
                        // BSD-derived hosts hand the accepted socket the
                        // listener's non-blocking flag, and serving a
                        // connection reads it as an ordinary blocking stream.
                        stream.set_nonblocking(false)?;
                        log_connection_error(serve_connection_with_relay(stream, root, relay));
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(err) => return Err(err.into()),
                }
            }
            eprintln!("Web smoke server completed after {}s", duration.as_secs());
            Ok(())
        }
        None => {
            for stream in listener.incoming() {
                log_connection_error(serve_connection_with_relay(stream?, root, relay));
            }
            Ok(())
        }
    }
}

fn log_connection_error(result: Result<(), CliError>) {
    if let Err(err) = result {
        eprintln!("Web development server request failed: {err}");
    }
}

#[cfg(test)]
fn serve_connection(stream: TcpStream, root: &Path) -> Result<(), CliError> {
    serve_connection_with_relay(stream, root, None)
}

fn serve_connection_with_relay(
    mut stream: TcpStream,
    root: &Path,
    relay: Option<&Arc<WebInspectRelay>>,
) -> Result<(), CliError> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;

    let Some((raw_head, header_end)) = read_http_head(&mut stream)? else {
        return Ok(());
    };
    let Ok(header_str) = std::str::from_utf8(&raw_head[..header_end]) else {
        return write_bad_request(&mut stream);
    };
    let mut lines = header_str.lines();
    let Some(request_line) = lines.next() else {
        return write_bad_request(&mut stream);
    };
    if request_line.len() > 8192 {
        return write_response(&mut stream, 414, "URI Too Long", "text/plain", b"URI too long", false);
    }

    let mut parts = request_line.split_whitespace();
    let Some(method) = parts.next() else {
        return write_bad_request(&mut stream);
    };
    let Some(target) = parts.next() else {
        return write_bad_request(&mut stream);
    };
    let Some(version) = parts.next() else {
        return write_bad_request(&mut stream);
    };
    if parts.next().is_some() || !version.starts_with("HTTP/") {
        return write_bad_request(&mut stream);
    }

    let mut ws_upgrade = false;
    for line in lines.take(100) {
        if line.len() > 8192 {
            return write_bad_request(&mut stream);
        }
        if let Some((name, val)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("upgrade")
            && val.trim().eq_ignore_ascii_case("websocket")
        {
            ws_upgrade = true;
        }
    }

    let path_only = target.split(['?', '#']).next().unwrap_or(target);
    if method == "GET" && ws_upgrade {
        if path_only == "/__acacia/inspect/player" {
            if let Some(relay) = relay {
                relay.handle_player_ws(PrefixedStream::new(raw_head, stream));
                return Ok(());
            }
            return write_response(
                &mut stream,
                404,
                "Not Found",
                "text/plain; charset=utf-8",
                b"not found",
                false,
            );
        }
        if path_only == "/__acacia/inspect/client" {
            if let Some(relay) = relay {
                relay.handle_client_ws(PrefixedStream::new(raw_head, stream));
                return Ok(());
            }
            return write_response(
                &mut stream,
                404,
                "Not Found",
                "text/plain; charset=utf-8",
                b"not found",
                false,
            );
        }
    }

    let head_only = match method {
        "GET" => false,
        "HEAD" => true,
        _ => {
            return write_response(
                &mut stream,
                405,
                "Method Not Allowed",
                "text/plain; charset=utf-8",
                b"method not allowed",
                false,
            );
        }
    };

    let path = match resolve_request_path(root, target) {
        Ok(path) => path,
        Err(PathResolutionError::BadRequest) => return write_bad_request(&mut stream),
        Err(PathResolutionError::Forbidden) => {
            return write_response(
                &mut stream,
                403,
                "Forbidden",
                "text/plain; charset=utf-8",
                b"forbidden",
                head_only,
            );
        }
        Err(PathResolutionError::NotFound) => {
            return write_response(
                &mut stream,
                404,
                "Not Found",
                "text/plain; charset=utf-8",
                b"not found",
                head_only,
            );
        }
    };
    let body = fs::read(&path)?;
    write_response(&mut stream, 200, "OK", content_type(&path), &body, head_only)
}

fn read_http_head(stream: &mut TcpStream) -> Result<Option<(Vec<u8>, usize)>, CliError> {
    let mut raw = Vec::with_capacity(512);
    let mut chunk = [0u8; 1024];
    loop {
        if let Some(end) = find_header_end(&raw) {
            return Ok(Some((raw, end)));
        }
        if raw.len() >= MAX_HTTP_HEADER_BYTES {
            return Err(CliError::Other("HTTP request headers exceeded limit".to_owned()));
        }
        match stream.read(&mut chunk) {
            Ok(0) => {
                if raw.is_empty() {
                    return Ok(None);
                }
                return Ok(Some((raw.clone(), raw.len())));
            }
            Ok(n) => raw.extend_from_slice(&chunk[..n]),
            Err(err) => return Err(err.into()),
        }
    }
}

pub(super) fn find_header_end(buf: &[u8]) -> Option<usize> {
    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
        return Some(pos + 4);
    }
    buf.windows(2).position(|w| w == b"\n\n").map(|pos| pos + 2)
}

fn write_bad_request(stream: &mut TcpStream) -> Result<(), CliError> {
    write_response(
        stream,
        400,
        "Bad Request",
        "text/plain; charset=utf-8",
        b"bad request",
        false,
    )
}

fn write_response(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    content_type: &str,
    body: &[u8],
    head_only: bool,
) -> Result<(), CliError> {
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nCross-Origin-Opener-Policy: same-origin\r\nCross-Origin-Embedder-Policy: require-corp\r\nCross-Origin-Resource-Policy: same-origin\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    if !head_only {
        stream.write_all(body)?;
    }
    stream.flush()?;
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PathResolutionError {
    BadRequest,
    Forbidden,
    NotFound,
}

fn resolve_request_path(root: &Path, target: &str) -> Result<PathBuf, PathResolutionError> {
    let encoded_path = target.split(['?', '#']).next().unwrap_or(target);
    if !encoded_path.starts_with('/') {
        return Err(PathResolutionError::BadRequest);
    }
    let decoded = percent_decode(encoded_path).ok_or(PathResolutionError::BadRequest)?;
    if decoded.contains('\0') || decoded.contains('\\') {
        return Err(PathResolutionError::BadRequest);
    }

    let relative = decoded.trim_start_matches('/');
    let relative = if relative.is_empty() {
        Path::new("index.html")
    } else {
        Path::new(relative)
    };
    let mut safe_relative = PathBuf::new();
    for component in relative.components() {
        match component {
            Component::Normal(part) => safe_relative.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(PathResolutionError::Forbidden);
            }
        }
    }

    let candidate = root.join(safe_relative);
    let candidate = candidate.canonicalize().map_err(|_| PathResolutionError::NotFound)?;
    if !candidate.starts_with(root) || !candidate.is_file() {
        return Err(PathResolutionError::Forbidden);
    }
    Ok(candidate)
}

fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = *bytes.get(index + 1)?;
            let low = *bytes.get(index + 2)?;
            decoded.push(hex_value(high)? * 16 + hex_value(low)?);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

fn hex_value(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("wasm") => "application/wasm",
        Some("json") => "application/json; charset=utf-8",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("svg") => "image/svg+xml",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("ttf") => "font/ttf",
        Some("eot") => "application/vnd.ms-fontobject",
        _ => "application/octet-stream",
    }
}

fn launch_default_browser(url: &str) -> Result<(), CliError> {
    let launch = browser_launch_command(std::env::consts::OS, url)?;
    let mut command = Command::new(launch.program);
    command.args(&launch.args);

    let status = command
        .status()
        .map_err(|err| CliError::Other(format!("failed to open the default browser: {err}")))?;
    if status.success() {
        Ok(())
    } else {
        Err(CliError::Other(format!(
            "default browser launcher exited with {status}"
        )))
    }
}

#[derive(Debug, PartialEq, Eq)]
struct BrowserLaunchCommand {
    program: &'static str,
    args: Vec<String>,
}

fn browser_launch_command(os: &str, url: &str) -> Result<BrowserLaunchCommand, CliError> {
    let launch = match os {
        "macos" => BrowserLaunchCommand {
            program: "open",
            args: vec![url.to_string()],
        },
        "windows" => BrowserLaunchCommand {
            program: "cmd",
            args: vec!["/C".to_string(), "start".to_string(), String::new(), url.to_string()],
        },
        "linux" | "freebsd" | "openbsd" | "netbsd" | "dragonfly" => BrowserLaunchCommand {
            program: "xdg-open",
            args: vec![url.to_string()],
        },
        other => {
            return Err(CliError::Other(format!(
                "opening the default browser is not supported on host OS `{other}`; rerun with --no-open"
            )));
        }
    };
    Ok(launch)
}

#[cfg(test)]
#[path = "../tests/run/web/mod.rs"]
mod tests;
