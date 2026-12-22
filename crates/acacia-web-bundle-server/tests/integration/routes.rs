use std::{
    io::{Read, Write},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use acacia_web_bundle_server::{
    ReplayStream, WebBundleResponse, WebBundleRoutes, WebBundleServer, WebBundleServerOptions,
};

use crate::{CONNECTION_TIMEOUT, Response, bundle, connect, exchange, get, plain, post, serve_routes};

/// Answers `/own` with what it was asked, and passes on everything else.
struct EchoRoutes;

impl WebBundleRoutes for EchoRoutes {
    fn answer(&self, method: &str, path: &str, body: &[u8]) -> Option<WebBundleResponse> {
        path.starts_with("/own")
            .then(|| plain(299, [method.as_bytes(), b" ", path.as_bytes(), b" ", body].concat()))
    }
}

#[test]
fn a_route_answers_ahead_of_the_files_or_passes() {
    let bundle = bundle(&[("own", "file"), ("other", "file")]);
    let server = serve_routes(bundle.path(), EchoRoutes);

    let own = get(server.address(), "/own?query=1");
    assert_eq!(own.text(), "GET /own ");
    assert!(own.head.starts_with("HTTP/1.1 299 \r\nContent-Type: text/plain\r\n"));
    assert_eq!(own.header("Cross-Origin-Embedder-Policy"), Some("require-corp"));
    assert_eq!(get(server.address(), "/own%20#part").text(), "GET /own%20 ");
    assert_eq!(post(server.address(), "/own", b"body").text(), "POST /own body");

    assert_eq!(get(server.address(), "/other").text(), "file");
    assert_eq!(post(server.address(), "/other", b"body").status(), 405);
    assert_eq!(get(server.address(), "/missing").status(), 404);
}

#[test]
fn a_route_answers_head_without_its_body() {
    let bundle = bundle(&[]);
    let server = serve_routes(bundle.path(), EchoRoutes);

    let head = exchange(server.address(), "HEAD /own HTTP/1.1\r\n\r\n");
    assert_eq!(head.status(), 299);
    assert_eq!(head.header("Content-Length"), Some("10"));
    assert!(head.body.is_empty());
}

#[test]
fn routes_that_write_nothing_refuse_everything() {
    struct NoRoutes;
    impl WebBundleRoutes for NoRoutes {}
    let bundle = bundle(&[]);
    let server = serve_routes(bundle.path(), NoRoutes);

    assert_eq!(get(server.address(), "/").text(), "player");
    assert_eq!(post(server.address(), "/", b"body").status(), 405);
    assert_eq!(
        exchange(server.address(), upgrade("GET", "/", "websocket")).text(),
        "player"
    );
}

#[test]
fn a_route_that_waits_holds_up_no_other_request() {
    struct HeldRoutes(Mutex<Receiver<()>>);
    impl WebBundleRoutes for HeldRoutes {
        fn answer(&self, _method: &str, path: &str, _body: &[u8]) -> Option<WebBundleResponse> {
            if path != "/held" {
                return None;
            }
            self.0.lock().unwrap().recv().unwrap();
            Some(plain(200, "released"))
        }
    }
    let bundle = bundle(&[]);
    let (release, held) = mpsc::channel();
    let server = serve_routes(bundle.path(), HeldRoutes(Mutex::new(held)));

    let mut client = connect(server.address());
    client.write_all(b"GET /held HTTP/1.1\r\n\r\n").unwrap();
    assert_eq!(get(server.address(), "/").text(), "player");
    release.send(()).unwrap();
    assert_eq!(Response::read(client).text(), "released");
}

#[test]
fn a_route_that_panics_fails_only_its_own_connection() {
    struct PanickingRoutes;
    impl WebBundleRoutes for PanickingRoutes {
        fn answer(&self, _method: &str, path: &str, _body: &[u8]) -> Option<WebBundleResponse> {
            assert_ne!(path, "/panic", "this route panics");
            None
        }
    }
    let bundle = bundle(&[]);
    let mut server = serve_routes(bundle.path(), PanickingRoutes);

    let mut client = connect(server.address());
    client.write_all(b"GET /panic HTTP/1.1\r\n\r\n").unwrap();
    let mut answer = Vec::new();
    client.read_to_end(&mut answer).unwrap();
    assert!(answer.is_empty());
    assert_eq!(get(server.address(), "/").text(), "player");
    server.stop();
}

fn upgrade(method: &str, path: &str, protocol: &str) -> String {
    format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\nupgrade: {protocol}\r\n\r\n")
}

/// Takes the upgrades of `/socket` and leaves their streams to the test.
struct SocketRoutes(Sender<ReplayStream>);

impl WebBundleRoutes for SocketRoutes {
    fn answer(&self, _method: &str, path: &str, body: &[u8]) -> Option<WebBundleResponse> {
        (path == "/refused").then(|| plain(200, body))
    }

    fn upgrade(self: Arc<Self>, path: &str, stream: ReplayStream) -> Result<(), ReplayStream> {
        if path != "/socket" {
            return Err(stream);
        }
        self.0.send(stream).unwrap();
        Ok(())
    }
}

#[test]
fn a_taken_upgrade_replays_its_request_and_outlives_the_server() {
    let bundle = bundle(&[]);
    let (taken, streams) = mpsc::channel();
    let mut server = serve_routes(bundle.path(), SocketRoutes(taken));
    let request = upgrade("GET", "/socket?token=1", "WebSocket") + "first frame";

    let mut client = connect(server.address());
    client.write_all(request.as_bytes()).unwrap();
    let mut taken = streams.recv().unwrap();
    assert_eq!(taken.get_ref().read_timeout().unwrap(), Some(CONNECTION_TIMEOUT));
    assert_eq!(taken.get_ref().write_timeout().unwrap(), Some(CONNECTION_TIMEOUT));
    server.stop();

    client.write_all(b", second frame").unwrap();
    let mut read = vec![0; request.len() + ", second frame".len()];
    taken.read_exact(&mut read).unwrap();
    assert_eq!(String::from_utf8(read).unwrap(), request + ", second frame");
    taken.write_all(b"answer").unwrap();
    taken.flush().unwrap();
    drop(taken);
    let mut answer = String::new();
    client.read_to_string(&mut answer).unwrap();
    assert_eq!(answer, "answer");
}

#[test]
fn a_refused_upgrade_is_answered_like_any_request() {
    let bundle = bundle(&[]);
    let (taken, streams) = mpsc::channel();
    let server = serve_routes(bundle.path(), SocketRoutes(taken));

    let with_body = "GET /refused HTTP/1.1\r\nUpgrade: websocket\r\nContent-Length: 4\r\n\r\nbody";
    assert_eq!(exchange(server.address(), with_body).text(), "body");
    assert_eq!(
        exchange(server.address(), upgrade("GET", "/", "websocket")).text(),
        "player"
    );
    let missing = exchange(server.address(), upgrade("GET", "/missing", "websocket"));
    assert_eq!(missing.status(), 404);

    for (method, protocol, status) in [("POST", "websocket", 405), ("GET", "h2c", 404)] {
        let response = exchange(server.address(), upgrade(method, "/socket", protocol));
        assert_eq!(response.status(), status, "{method} {protocol}");
    }
    assert_eq!(get(server.address(), "/socket").status(), 404);
    assert!(streams.try_recv().is_err());
}

#[test]
fn an_upgrade_refused_after_the_server_stopped_is_closed() {
    struct LateRoutes {
        offered: Sender<()>,
        refuse: Mutex<Receiver<()>>,
    }
    impl WebBundleRoutes for LateRoutes {
        fn upgrade(self: Arc<Self>, _path: &str, stream: ReplayStream) -> Result<(), ReplayStream> {
            self.offered.send(()).unwrap();
            self.refuse.lock().unwrap().recv().unwrap();
            Err(stream)
        }
    }
    let bundle = bundle(&[]);
    let (offered, offers) = mpsc::channel();
    let (refuse, refusals) = mpsc::channel();
    let routes = LateRoutes {
        offered,
        refuse: Mutex::new(refusals),
    };
    let mut server = serve_routes(bundle.path(), routes);
    let mut answer = Vec::new();

    let mut client = connect(server.address());
    client.write_all(upgrade("GET", "/", "websocket").as_bytes()).unwrap();
    offers.recv().unwrap();
    let mut idle = connect(server.address());
    let stopping = thread::spawn(move || server.stop());
    // The server closes an idle connection this early only when it stops.
    idle.read_to_end(&mut answer).unwrap();
    refuse.send(()).unwrap();
    stopping.join().unwrap();
    client.read_to_end(&mut answer).unwrap();
    assert!(answer.is_empty());
}

#[test]
fn an_upgrade_without_routes_is_answered_from_the_files() {
    let bundle = bundle(&[]);
    let server = crate::serve(bundle.path());

    let missing = exchange(server.address(), upgrade("GET", "/socket", "websocket"));
    assert_eq!(missing.status(), 404);
}

/// How long `/next` waits for a frame.
const FRAME_WAIT: Duration = Duration::from_millis(200);

/// A page's side of a test session: it asks for frames, and posts its answers
/// and what it wrote to its console.
struct SessionRoutes {
    frames: Mutex<Receiver<Vec<u8>>>,
    posted: Sender<(String, Vec<u8>)>,
}

impl WebBundleRoutes for SessionRoutes {
    fn answer(&self, method: &str, path: &str, body: &[u8]) -> Option<WebBundleResponse> {
        match (method, path) {
            ("GET", "/session/next") => Some(match self.frames.lock().unwrap().recv_timeout(FRAME_WAIT) {
                Ok(frame) => WebBundleResponse {
                    status: 200,
                    content_type: "application/json",
                    body: frame,
                },
                Err(_) => plain(204, ""),
            }),
            ("POST", "/session/answer" | "/session/console") => {
                let posted = (path.to_owned(), body.to_owned());
                self.posted.send(posted).unwrap();
                Some(plain(204, ""))
            }
            ("GET", "/session/console.js" | "/session/bridge.js") => Some(WebBundleResponse {
                status: 200,
                content_type: "text/javascript",
                body: path.into(),
            }),
            _ => None,
        }
    }
}

#[test]
fn routes_can_carry_a_page_test_session() {
    const SCRIPTS: &str = "<script src=\"/session/console.js\"></script>\
         <script type=\"module\" src=\"/session/bridge.js\"></script>";
    let bundle = bundle(&[]);
    let (send_frame, frames) = mpsc::channel();
    let (posted, received) = mpsc::channel();
    let options = WebBundleServerOptions {
        index_suffix: SCRIPTS.to_owned(),
        routes: Some(Arc::new(SessionRoutes {
            frames: Mutex::new(frames),
            posted,
        })),
        ..Default::default()
    };
    let server = WebBundleServer::start(bundle.path(), options).unwrap();
    let address = server.address();

    assert_eq!(get(address, "/").text(), format!("player{SCRIPTS}"));
    for script in ["/session/console.js", "/session/bridge.js"] {
        let response = get(address, script);
        assert_eq!(response.text(), script);
        assert_eq!(response.header("Content-Type"), Some("text/javascript"));
    }

    let asked = Instant::now();
    let empty = get(address, "/session/next");
    assert!(asked.elapsed() >= FRAME_WAIT);
    assert_eq!((empty.status(), empty.header("Content-Length")), (204, Some("0")));

    let waiting = thread::spawn(move || get(address, "/session/next"));
    send_frame.send(b"{\"id\":1}".to_vec()).unwrap();
    let frame = waiting.join().unwrap();
    assert_eq!((frame.status(), frame.text()), (200, "{\"id\":1}"));

    for (path, body) in [("/session/console", "[]"), ("/session/answer", "{\"id\":1}")] {
        assert_eq!(post(address, path, body.as_bytes()).status(), 204);
        assert_eq!(received.recv().unwrap(), (path.to_owned(), body.into()));
    }
    assert_eq!(post(address, "/session/next", b"").status(), 405);
}
