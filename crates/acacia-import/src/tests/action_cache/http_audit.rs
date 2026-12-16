use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use acacia_asset::hash_bytes;

use super::super::{ActionCacheError, ActionCacheTransport, HttpActionCacheTransport};
use super::{
    ResponseSpec, accept_before, descriptor_bytes, empty_manifest, fixture_record, read_request, write_response,
};

#[test]
fn http_fetch_allows_progressing_body_beyond_ten_seconds() {
    let object = b"slow!!".to_vec();
    let record = fixture_record(&object);
    let descriptor = descriptor_bytes(&record, &object);
    let action_path = format!("/actions/sha256/{}", record.action.sha256());
    let object_path = format!("/objects/sha256/{}", hash_bytes(&object));
    let (listener, endpoint) = bind_server();
    let server = std::thread::spawn(move || {
        let mut descriptor_stream = accept_before(&listener, Instant::now() + Duration::from_secs(10));
        let descriptor_request = read_request(&descriptor_stream);
        assert_eq!(descriptor_request.method, "GET");
        assert_eq!(descriptor_request.path, action_path);
        write_response(&mut descriptor_stream, ResponseSpec::ok_json(descriptor));

        let mut object_stream = accept_before(&listener, Instant::now() + Duration::from_secs(10));
        let object_request = read_request(&object_stream);
        assert_eq!(object_request.method, "GET");
        assert_eq!(object_request.path, object_path);
        write_object_headers(&mut object_stream, object.len());
        for byte in object {
            std::thread::sleep(Duration::from_secs(2));
            object_stream.write_all(&[byte]).expect("write progressing object byte");
            object_stream.flush().expect("flush progressing object");
        }
    });
    let transport = HttpActionCacheTransport::new(&endpoint, None).expect("cache transport");
    let temp = tempfile::tempdir().expect("cache output root");
    let output_dir = temp.path().join("savepoint");
    std::fs::create_dir(&output_dir).expect("savepoint directory");
    let started = Instant::now();

    let cached = transport
        .fetch(&record.action, &empty_manifest(), &output_dir)
        .expect("progressing response must not hit a total-transfer deadline")
        .expect("cache hit");

    assert!(started.elapsed() > Duration::from_secs(10));
    assert_eq!(
        std::fs::read(&cached.result.outputs[0].output_path).expect("cached output"),
        b"slow!!"
    );
    server.join().expect("slow cache server");
}

#[test]
fn http_store_conflict_verification_never_creates_source_adjacent_temp() {
    let object = b"immutable object bytes".to_vec();
    let record = fixture_record(&object);
    let object_path = format!("/objects/sha256/{}", hash_bytes(&object));
    let action_path = format!("/actions/sha256/{}", record.action.sha256());
    let (paused_tx, paused_rx) = mpsc::channel();
    let (resume_tx, resume_rx) = mpsc::channel();
    let server = start_paused_conflict_server(object.clone(), object_path, action_path, paused_tx, resume_rx);
    let transport = HttpActionCacheTransport::new(&server.endpoint, None).expect("cache transport");
    let source_dir = tempfile::tempdir().expect("source object directory");
    let source_path = source_dir.path().join("artifact.bin");
    std::fs::write(&source_path, &object).expect("source object");

    let store = std::thread::spawn(move || transport.store(&record, &[source_path]));
    paused_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("verification response paused");

    let entries = std::fs::read_dir(source_dir.path())
        .expect("source object directory")
        .map(|entry| entry.expect("source object entry").file_name())
        .collect::<Vec<_>>();
    assert_eq!(entries, [std::ffi::OsString::from("artifact.bin")]);

    resume_tx.send(()).expect("resume verification response");
    store.join().expect("cache store thread").expect("cache store");
    server.finish();
}

#[test]
fn action_fetch_times_out_waiting_for_response_headers() {
    let record = fixture_record(b"never served");
    let action_path = format!("/actions/sha256/{}", record.action.sha256());
    let (server, request_seen, release_server) = start_stalled_server("GET", action_path);
    let transport = HttpActionCacheTransport::new(&server.endpoint, None).expect("cache transport");
    let output_dir = tempfile::tempdir().expect("cache output root");
    let fetch = std::thread::spawn(move || {
        let started = Instant::now();
        let result = transport.fetch(&record.action, &empty_manifest(), output_dir.path());
        (started.elapsed(), result)
    });
    request_seen
        .recv_timeout(Duration::from_secs(10))
        .expect("action GET received");

    let (elapsed, result) = fetch.join().expect("action fetch thread");
    let error = result.expect_err("stalled action GET must time out");

    assert!(elapsed >= Duration::from_secs(9));
    assert!(elapsed < Duration::from_secs(15));
    assert!(
        matches!(
            error,
            ActionCacheError::Http {
                operation: "action fetch",
                source: ureq::Error::Timeout(ureq::Timeout::RecvResponse),
            }
        ),
        "{error:?}"
    );
    release_server.send(()).expect("release stalled server");
    server.finish();
}

#[test]
fn zero_byte_object_put_times_out_waiting_for_response_headers() {
    let object = Vec::new();
    let record = fixture_record(&object);
    let object_path = format!("/objects/sha256/{}", hash_bytes(&object));
    let (server, request_seen, release_server) = start_stalled_server("PUT", object_path);
    let transport = HttpActionCacheTransport::new(&server.endpoint, None).expect("cache transport");
    let source_dir = tempfile::tempdir().expect("source object directory");
    let source_path = source_dir.path().join("empty.bin");
    std::fs::write(&source_path, &object).expect("zero-byte source object");
    let store = std::thread::spawn(move || {
        let started = Instant::now();
        let result = transport.store(&record, &[source_path]);
        (started.elapsed(), result)
    });
    request_seen
        .recv_timeout(Duration::from_secs(10))
        .expect("zero-byte PUT received");

    let (elapsed, result) = store.join().expect("zero-byte store thread");
    let error = result.expect_err("stalled zero-byte PUT must time out");

    assert!(elapsed >= Duration::from_secs(9));
    assert!(elapsed < Duration::from_secs(15));
    assert!(matches!(
        error,
        ActionCacheError::Http {
            operation: "object store",
            source: ureq::Error::Timeout(ureq::Timeout::RecvResponse),
        }
    ));
    release_server.send(()).expect("release stalled server");
    server.finish();
}

struct AuditServer {
    endpoint: String,
    worker: JoinHandle<()>,
}

impl AuditServer {
    fn finish(self) {
        self.worker.join().expect("audit cache server");
    }
}

fn bind_server() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind audit cache");
    listener.set_nonblocking(true).expect("nonblocking audit cache");
    let endpoint = format!("http://{}", listener.local_addr().expect("audit cache address"));
    (listener, endpoint)
}

fn start_paused_conflict_server(
    object: Vec<u8>,
    object_path: String,
    action_path: String,
    paused: Sender<()>,
    resume: Receiver<()>,
) -> AuditServer {
    let (listener, endpoint) = bind_server();
    let worker = std::thread::spawn(move || {
        let mut put_object = accept_before(&listener, Instant::now() + Duration::from_secs(10));
        let put_object_request = read_request(&put_object);
        assert_eq!(put_object_request.method, "PUT");
        assert_eq!(put_object_request.path, object_path);
        assert_eq!(put_object_request.body, object);
        write_response(&mut put_object, ResponseSpec::status(412));

        let mut get_object = accept_before(&listener, Instant::now() + Duration::from_secs(10));
        let get_object_request = read_request(&get_object);
        assert_eq!(get_object_request.method, "GET");
        assert_eq!(get_object_request.path, object_path);
        write_object_headers(&mut get_object, object.len());
        let split = object.len() / 2;
        get_object
            .write_all(&object[..split])
            .expect("write first verification chunk");
        get_object.flush().expect("flush first verification chunk");
        paused.send(()).expect("signal paused verification");
        resume
            .recv_timeout(Duration::from_secs(10))
            .expect("resume paused verification");
        get_object
            .write_all(&object[split..])
            .expect("write final verification chunk");
        get_object.flush().expect("flush final verification chunk");

        let mut put_action = accept_before(&listener, Instant::now() + Duration::from_secs(10));
        let put_action_request = read_request(&put_action);
        assert_eq!(put_action_request.method, "PUT");
        assert_eq!(put_action_request.path, action_path);
        write_response(&mut put_action, ResponseSpec::status(201));
    });
    AuditServer { endpoint, worker }
}

/// Accepts one bodiless request and never answers it until released.
fn start_stalled_server(method: &'static str, path: String) -> (AuditServer, Receiver<()>, Sender<()>) {
    let (listener, endpoint) = bind_server();
    let (request_seen_tx, request_seen_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let stream = accept_before(&listener, Instant::now() + Duration::from_secs(10));
        let request = read_request(&stream);
        assert_eq!(request.method, method);
        assert_eq!(request.path, path);
        assert!(request.body.is_empty());
        request_seen_tx.send(()).expect("signal stalled request");
        release_rx
            .recv_timeout(Duration::from_secs(15))
            .expect("release stalled request");
    });
    (AuditServer { endpoint, worker }, request_seen_rx, release_tx)
}

fn write_object_headers(stream: &mut TcpStream, content_length: usize) {
    let headers = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {content_length}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n"
    );
    stream
        .write_all(headers.as_bytes())
        .expect("write object response headers");
    stream.flush().expect("flush object response headers");
}

#[test]
fn validate_response_headers_permits_identity_and_rejects_compressed_encoding() {
    let identity = ureq::http::Response::builder()
        .status(200)
        .header("content-type", "application/json")
        .header("content-encoding", "identity")
        .body(ureq::Body::builder().data(&b"{}"[..]))
        .expect("identity response");
    super::super::http::validate_response_headers(&identity, "fetch action", "application/json")
        .expect("identity content encoding is accepted");

    let compressed = ureq::http::Response::builder()
        .status(200)
        .header("content-type", "application/json")
        .header("content-encoding", "gzip")
        .body(ureq::Body::builder().data(&b"{}"[..]))
        .expect("gzip response");
    let error = super::super::http::validate_response_headers(&compressed, "fetch action", "application/json")
        .expect_err("non-identity content encoding must fail");
    assert!(matches!(
        error,
        ActionCacheError::UnexpectedContentEncoding { actual, .. } if actual == "gzip"
    ));
}

#[test]
fn cache_temp_file_surfaces_non_collision_open_errors_directly() {
    let dir = tempfile::tempdir().expect("tempdir");
    let missing = dir.path().join("missing");
    match super::super::http::CacheTempFile::create(&missing) {
        Err(ActionCacheError::IO { source, .. }) => assert_eq!(source.kind(), std::io::ErrorKind::NotFound),
        Err(other) => panic!("expected I/O NotFound error, got {other:?}"),
        Ok(_) => panic!("missing directory cannot hold a temp file"),
    }
}
