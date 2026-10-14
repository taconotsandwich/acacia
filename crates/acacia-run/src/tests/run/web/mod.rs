use super::*;
use std::io::Read;

#[test]
fn resolves_root_and_rejects_traversal() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("index.html"), "ok").unwrap();
    let root = temp.path().canonicalize().unwrap();

    assert_eq!(
        resolve_request_path(&root, "/").unwrap(),
        root.join("index.html")
    );
    assert_eq!(
        resolve_request_path(&root, "/%2e%2e/secret"),
        Err(PathResolutionError::Forbidden)
    );
    assert_eq!(
        resolve_request_path(&root, "/..\\secret"),
        Err(PathResolutionError::BadRequest)
    );
}

#[test]
fn reports_browser_asset_content_types() {
    assert_eq!(content_type(Path::new("runtime.wasm")), "application/wasm");
    assert_eq!(
        content_type(Path::new("main.js")),
        "text/javascript; charset=utf-8"
    );
    assert_eq!(
        content_type(Path::new("data.acaciapack")),
        "application/octet-stream"
    );
}

#[test]
fn serves_get_and_head_requests() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("index.html"), "player").unwrap();
    fs::write(temp.path().join("worker.js"), "self.onmessage = () => {};").unwrap();
    let root = temp.path().canonicalize().unwrap();

    let get = request_once(&root, "GET / HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(get.starts_with("HTTP/1.1 200 OK\r\n"));
    assert!(get.ends_with("\r\n\r\nplayer"));

    let head = request_once(&root, "HEAD / HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n"));
    assert!(head.ends_with("\r\n\r\n"));
    assert!(!head.ends_with("player"));

    let worker = request_once(&root, "GET /worker.js HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(worker.starts_with("HTTP/1.1 200 OK\r\n"));
    for response in [&get, &head, &worker] {
        assert!(response.contains("\r\nCross-Origin-Opener-Policy: same-origin\r\n"));
        assert!(response.contains("\r\nCross-Origin-Embedder-Policy: require-corp\r\n"));
        assert!(response.contains("\r\nCross-Origin-Resource-Policy: same-origin\r\n"));
    }
}

#[test]
fn builds_default_browser_commands_for_desktop_hosts() {
    let url = "http://127.0.0.1:4321/";
    assert_eq!(
        browser_launch_command("macos", url).unwrap(),
        BrowserLaunchCommand {
            program: "open",
            args: vec![url.to_string()],
        }
    );
    assert_eq!(
        browser_launch_command("windows", url).unwrap(),
        BrowserLaunchCommand {
            program: "cmd",
            args: vec![
                "/C".to_string(),
                "start".to_string(),
                String::new(),
                url.to_string(),
            ],
        }
    );
    assert_eq!(
        browser_launch_command("linux", url).unwrap(),
        BrowserLaunchCommand {
            program: "xdg-open",
            args: vec![url.to_string()],
        }
    );
}

#[test]
fn rejects_unknown_browser_launcher_hosts() {
    let err = browser_launch_command("unknown-os", "http://127.0.0.1/").unwrap_err();
    assert!(err.to_string().contains("--no-open"));
}

fn request_once(root: &Path, request: &str) -> String {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let root = root.to_path_buf();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        serve_connection(stream, &root).unwrap();
    });

    let mut client = TcpStream::connect(address).unwrap();
    client.write_all(request.as_bytes()).unwrap();
    client.shutdown(std::net::Shutdown::Write).unwrap();
    let mut response = String::new();
    client.read_to_string(&mut response).unwrap();
    server.join().unwrap();
    response
}
