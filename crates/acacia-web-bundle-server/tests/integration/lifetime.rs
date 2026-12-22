use std::{
    io::Write,
    net::{Ipv4Addr, TcpListener, TcpStream},
    time::Instant,
};

use acacia_web_bundle_server::{
    WebBundleResponse, WebBundleRoutes, WebBundleServer, WebBundleServerError, WebBundleServerOptions,
};

use crate::{CONNECTION_TIMEOUT, bundle, connect, get, plain, serve, serve_routes};

#[test]
fn a_server_answers_on_loopback_until_it_is_stopped() {
    let bundle = bundle(&[]);
    let mut server = serve(bundle.path());
    let address = server.address();

    assert_eq!(address.ip(), Ipv4Addr::LOCALHOST);
    assert_eq!(server.url(), format!("http://127.0.0.1:{}/", address.port()));
    assert_eq!(get(address, "/").text(), "player");

    server.stop();
    assert!(TcpStream::connect(address).is_err());
    server.stop();
    assert_eq!(server.address(), address);
}

#[test]
fn a_dropped_server_is_stopped() {
    let bundle = bundle(&[]);
    let server = serve(bundle.path());
    let address = server.address();

    drop(server);
    assert!(TcpStream::connect(address).is_err());
}

#[test]
fn a_busy_port_is_named_in_the_error() {
    let bundle = bundle(&[]);
    let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let taken_port = taken.local_addr().unwrap().port();
    let options = WebBundleServerOptions {
        port: taken_port,
        ..Default::default()
    };

    let error = WebBundleServer::start(bundle.path(), options).err().unwrap();
    assert!(matches!(&error, WebBundleServerError::Bind { port, .. } if *port == taken_port));
    assert!(
        error.to_string().starts_with(&format!(
            "failed to bind the Web development server on port {taken_port}: "
        )),
        "{error}"
    );
}

#[test]
fn a_root_that_is_no_directory_is_named_in_the_error() {
    let bundle = bundle(&[]);

    for root in [bundle.path().join("missing"), bundle.path().join("index.html")] {
        let error = WebBundleServer::start(&root, WebBundleServerOptions::default())
            .err()
            .unwrap();
        assert!(matches!(&error, WebBundleServerError::RootNotDirectory { path } if *path == root));
        assert_eq!(
            error.to_string(),
            format!("Web bundle root {} is not a directory", root.display())
        );
    }
}

#[test]
fn an_idle_connection_holds_up_no_other() {
    let bundle = bundle(&[]);
    let server = serve(bundle.path());

    let started = Instant::now();
    let idle = [connect(server.address()), connect(server.address())];
    for _ in 0..3 {
        assert_eq!(get(server.address(), "/").text(), "player");
    }
    assert!(started.elapsed() < CONNECTION_TIMEOUT);
    drop(idle);
}

/// Answers `/large` with more than the socket buffers of both sides hold.
struct LargeRoutes;

impl WebBundleRoutes for LargeRoutes {
    fn answer(&self, _method: &str, path: &str, _body: &[u8]) -> Option<WebBundleResponse> {
        (path == "/large").then(|| plain(200, vec![0; 64 * 1024 * 1024]))
    }
}

#[test]
fn stopping_ends_every_unfinished_request() {
    let bundle = bundle(&[]);
    let mut server = serve_routes(bundle.path(), LargeRoutes);

    let started = Instant::now();
    let clients = [
        "",
        "GET / HT",
        "GET / HTTP/1.1\r\nHost: localhost\r\n",
        "POST / HTTP/1.1\r\nContent-Length: 10\r\n\r\nhalf",
        "GET /large HTTP/1.1\r\n\r\n",
    ]
    .map(|request| {
        let mut client = connect(server.address());
        client.write_all(request.as_bytes()).unwrap();
        client
    });
    // Connections are accepted in order, so all of those are open by now.
    assert_eq!(get(server.address(), "/").text(), "player");
    clients[4].peek(&mut [0]).unwrap();

    server.stop();
    assert!(
        started.elapsed() < CONNECTION_TIMEOUT,
        "the server waited out a connection's timeout"
    );
    drop(clients);
}

#[test]
fn a_connection_that_fails_leaves_the_server_running() {
    let bundle = bundle(&[]);
    let server = serve_routes(bundle.path(), LargeRoutes);

    for request in [
        "GET / HT",
        "POST / HTTP/1.1\r\nContent-Length: 10\r\n\r\nhalf",
        "GET /large HTTP/1.1\r\n\r\n",
    ] {
        let mut client = connect(server.address());
        client.write_all(request.as_bytes()).unwrap();
        drop(client);
        assert_eq!(get(server.address(), "/").text(), "player");
    }
}
