use std::fs;

use acacia_web_bundle_server::{WebBundleServer, WebBundleServerOptions};

use crate::{bundle, exchange, get, serve};

#[test]
fn a_directory_serves_its_index_and_a_query_is_left_out() {
    let bundle = bundle(&[
        ("nested/index.html", "nested"),
        ("nested/two words.js", "script"),
        ("nested/höhe.json", "{}"),
    ]);
    let server = serve(bundle.path());

    for (path, body) in [
        ("/", "player"),
        ("/index.html", "player"),
        ("/./index.html", "player"),
        ("//index.html", "player"),
        ("/?inspect_token=1", "player"),
        ("/nested", "nested"),
        ("/nested/", "nested"),
        ("/nested/?cache=off", "nested"),
        ("/nested/two%20words.js#part", "script"),
        ("/nested/h%C3%B6he.json", "{}"),
        ("/nested/h%c3%b6he.json", "{}"),
    ] {
        let response = get(server.address(), path);
        assert_eq!((response.status(), response.text()), (200, body), "{path}");
    }
}

#[test]
fn a_path_that_leaves_the_root_is_forbidden() {
    let bundle = bundle(&[]);
    let server = serve(bundle.path());

    for path in [
        "/../secret",
        "/%2e%2e/secret",
        "/%2E%2E/secret",
        "/..%2fsecret",
        "/nested/../../secret",
        "/nested/../index.html",
    ] {
        assert_eq!(get(server.address(), path).status(), 403, "{path}");
    }
}

#[cfg(unix)]
#[test]
fn a_symlink_is_followed_only_inside_the_root() {
    use std::os::unix::fs::symlink;

    let outside = bundle(&[("secret.txt", "secret")]);
    let bundle = bundle(&[("data.bin", "inside"), ("escaping/page.html", "page")]);
    let root = bundle.path();
    symlink(root.join("data.bin"), root.join("linked.wasm")).unwrap();
    symlink(outside.path().join("secret.txt"), root.join("secret.txt")).unwrap();
    symlink(outside.path(), root.join("outside")).unwrap();
    symlink(outside.path().join("index.html"), root.join("escaping/index.html")).unwrap();
    symlink(root.join("missing"), root.join("dangling")).unwrap();
    let server = serve(root);

    let inside = get(server.address(), "/linked.wasm");
    assert_eq!((inside.status(), inside.text()), (200, "inside"));
    assert_eq!(inside.header("Content-Type"), Some("application/wasm"));
    for path in ["/secret.txt", "/outside", "/outside/secret.txt", "/escaping/"] {
        assert_eq!(get(server.address(), path).status(), 403, "{path}");
    }
    assert_eq!(get(server.address(), "/dangling").status(), 404);
}

#[cfg(unix)]
#[test]
fn a_root_behind_a_symlink_is_served() {
    let bundle = bundle(&[]);
    let links = tempfile::tempdir().unwrap();
    let root = links.path().join("root");
    std::os::unix::fs::symlink(bundle.path(), &root).unwrap();

    assert_eq!(get(serve(&root).address(), "/").text(), "player");
}

#[test]
fn a_path_without_a_file_is_not_found() {
    let bundle = bundle(&[("empty/page.html", "page")]);
    fs::create_dir_all(bundle.path().join("odd/index.html")).unwrap();
    let server = serve(bundle.path());

    for path in ["/missing", "/index.html/missing", "/empty/", "/odd/"] {
        assert_eq!(get(server.address(), path).status(), 404, "{path}");
    }
}

#[test]
fn a_path_no_file_can_have_is_malformed() {
    let bundle = bundle(&[]);
    let server = serve(bundle.path());

    for path in [
        "/..\\secret",
        "/%5csecret",
        "/index%00.html",
        "/%",
        "/%2",
        "/%zz",
        "/%2z",
        "/%+1",
        "/%ff",
        "index.html",
        "http://localhost/",
    ] {
        assert_eq!(get(server.address(), path).status(), 400, "{path}");
    }
}

#[test]
fn a_content_type_comes_from_the_extension_in_any_case() {
    let types = [
        ("page.html", "text/html; charset=utf-8"),
        ("main.js", "text/javascript; charset=utf-8"),
        ("chunk.mjs", "text/javascript; charset=utf-8"),
        ("style.css", "text/css; charset=utf-8"),
        ("manifest.json", "application/json; charset=utf-8"),
        ("runtime.wasm", "application/wasm"),
        ("LOUD.WASM", "application/wasm"),
        ("icon.png", "image/png"),
        ("photo.jpg", "image/jpeg"),
        ("photo.jpeg", "image/jpeg"),
        ("anim.gif", "image/gif"),
        ("logo.svg", "image/svg+xml"),
        ("favicon.ico", "image/x-icon"),
        ("font.woff", "font/woff"),
        ("font.woff2", "font/woff2"),
        ("font.ttf", "font/ttf"),
        ("font.eot", "application/vnd.ms-fontobject"),
        ("sound.wav", "audio/wav"),
        ("sound.ogg", "audio/ogg"),
        ("sound.opus", "audio/opus"),
        ("sound.flac", "audio/flac"),
        ("movie.mp4", "video/mp4"),
        ("movie.webm", "video/webm"),
        ("data.acaciapack", "application/octet-stream"),
        ("LICENSE", "application/octet-stream"),
    ];
    let bundle = bundle(&types.map(|(file, _)| (file, file)));
    let server = serve(bundle.path());

    for (file, content_type) in types {
        let response = get(server.address(), &format!("/{file}"));
        assert_eq!((response.status(), response.text()), (200, file));
        assert_eq!(response.header("Content-Type"), Some(content_type), "{file}");
    }
}

#[test]
fn every_response_carries_the_same_headers() {
    let bundle = bundle(&[]);
    let server = serve(bundle.path());
    let head = |status: &str, content_type: &str, length: usize| {
        format!(
            "HTTP/1.1 {status}\r\n\
             Content-Type: {content_type}\r\n\
             Content-Length: {length}\r\n\
             Cache-Control: no-store\r\n\
             X-Content-Type-Options: nosniff\r\n\
             Cross-Origin-Opener-Policy: same-origin\r\n\
             Cross-Origin-Embedder-Policy: require-corp\r\n\
             Cross-Origin-Resource-Policy: same-origin\r\n\
             Connection: close"
        )
    };

    let page = get(server.address(), "/");
    assert_eq!(page.head, head("200 OK", "text/html; charset=utf-8", 6));
    let long_line = format!("GET /{} HTTP/1.1\r\n\r\n", "a".repeat(8192));
    let long_head = format!("GET / HTTP/1.1\r\nPad: {}\r\n\r\n", "a".repeat(64 * 1024));
    for (request, status) in [
        ("GET /% HTTP/1.1\r\n\r\n", "400 Bad Request"),
        ("GET /../secret HTTP/1.1\r\n\r\n", "403 Forbidden"),
        ("GET /missing HTTP/1.1\r\n\r\n", "404 Not Found"),
        ("PUT / HTTP/1.1\r\n\r\n", "405 Method Not Allowed"),
        (
            "POST / HTTP/1.1\r\nContent-Length: 16777217\r\n\r\n",
            "413 Content Too Large",
        ),
        (long_line.as_str(), "414 URI Too Long"),
        (long_head.as_str(), "431 Request Header Fields Too Large"),
    ] {
        let response = exchange(server.address(), request);
        let reason = &status[4..];
        assert_eq!(response.head, head(status, "text/plain; charset=utf-8", reason.len()));
        assert_eq!(response.text(), reason);
    }
}

#[test]
fn head_has_the_headers_of_get_and_no_body() {
    let bundle = bundle(&[("worker.js", "self.onmessage = () => {};")]);
    let server = serve(bundle.path());

    for target in [
        "/ HTTP/1.1",
        "/worker.js HTTP/1.1",
        "/missing HTTP/1.1",
        "/../secret HTTP/1.1",
        "/% HTTP/1.1",
        "/ HTTP/1.1 extra",
    ] {
        let get = exchange(server.address(), format!("GET {target}\r\n\r\n"));
        let head = exchange(server.address(), format!("HEAD {target}\r\n\r\n"));
        assert_eq!(head.head, get.head, "{target}");
        assert!(!get.body.is_empty(), "{target}");
        assert!(head.body.is_empty(), "{target}");
    }
}

#[test]
fn the_suffix_ends_the_root_index_and_no_other_file() {
    let bundle = bundle(&[("nested/index.html", "nested"), ("page.html", "page")]);
    let options = WebBundleServerOptions {
        index_suffix: "<script src=\"/bridge.js\"></script>".to_owned(),
        ..Default::default()
    };
    let server = WebBundleServer::start(bundle.path(), options).unwrap();

    for (path, body) in [
        ("/", "player<script src=\"/bridge.js\"></script>"),
        ("/index.html", "player<script src=\"/bridge.js\"></script>"),
        ("/nested/", "nested"),
        ("/page.html", "page"),
    ] {
        let response = get(server.address(), path);
        assert_eq!(response.text(), body, "{path}");
        assert_eq!(response.header("Content-Length"), Some(body.len().to_string().as_str()));
    }
}
