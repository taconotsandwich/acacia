use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportManifest, ImportPrimaryInput, ImportRecord, ImportTarget,
    ImporterActionIdentity, ImporterImplementation, ImporterSettings, ManifestOutput, hash_bytes,
};
use acacia_core::AssetId;

use super::schema::{ActionDescriptor, DESCRIPTOR_SCHEMA, ObjectDescriptor, canonical_descriptor_bytes};
use super::{ActionCacheError, ActionCacheTransport, CachedImport, HttpActionCacheTransport};

mod http_audit;
mod schema_limits;

fn fixture_record(object: &[u8]) -> ImportRecord {
    let asset_id = AssetId::new();
    let source_key = AssetKey::project(format!("assets/{asset_id}.cache-test")).expect("canonical fixture source key");
    let primary = ImportPrimaryInput::new(asset_id, source_key, hash_bytes(b"source")).expect("fixture primary");
    let importer = ImporterActionIdentity::new(
        "test.cache",
        "1",
        "cache-test",
        "acacia-core",
        "acacia-test-engine",
        ImporterImplementation::BuiltIn,
    )
    .expect("fixture importer identity");
    let action = ImportActionIdentity::new(
        primary,
        Vec::new(),
        Vec::new(),
        ImporterSettings::empty(),
        ImportTarget::default(),
        importer,
    )
    .expect("fixture action");
    ImportRecord {
        action,
        outputs: vec![ManifestOutput {
            asset_id,
            subasset: None,
            type_name: "CacheFixture".to_string(),
            object_sha256: hash_bytes(object),
            dependencies: Vec::new(),
            references: Vec::new(),
        }],
    }
}

fn descriptor_bytes(record: &ImportRecord, object: &[u8]) -> Vec<u8> {
    canonical_descriptor_bytes(&ActionDescriptor {
        schema: DESCRIPTOR_SCHEMA,
        record: record.clone(),
        objects: vec![ObjectDescriptor {
            sha256: hash_bytes(object),
            size_bytes: object.len() as u64,
        }],
    })
    .expect("canonical fixture descriptor")
}

fn empty_manifest() -> ImportManifest {
    ImportManifest::new(ImportTarget::default())
}

#[test]
fn authenticated_http_endpoint_is_rejected_without_exposing_token() {
    let token = "resolved-secret-token";
    let error = match HttpActionCacheTransport::new("http://127.0.0.1:9000", Some(token)) {
        Ok(_) => panic!("authenticated plain HTTP endpoint must be rejected"),
        Err(error) => error,
    };

    assert!(matches!(error, ActionCacheError::AuthenticatedEndpointRequiresHttps));
    assert!(!error.to_string().contains(token));
    assert!(!format!("{error:?}").contains(token));
    for endpoint in ["http://cache.example.test", "http://localhost:9000", "http://192.0.2.1"] {
        assert!(matches!(
            HttpActionCacheTransport::new(endpoint, None),
            Err(ActionCacheError::AnonymousHttpEndpointRequiresLoopback)
        ));
    }
    assert!(HttpActionCacheTransport::new("http://127.42.0.1:9000", None).is_ok());
    assert!(HttpActionCacheTransport::new("http://[::1]:9000", None).is_ok());
    assert!(HttpActionCacheTransport::new("https://cache.example.test", Some(token)).is_ok());
}

#[test]
fn http_fetch_streams_validated_objects_into_generated_outputs() {
    let object = b"cached object bytes".to_vec();
    let record = fixture_record(&object);
    let descriptor = descriptor_bytes(&record, &object);
    let action_digest = record.action.sha256();
    let object_digest = hash_bytes(&object);
    let server = MockServer::start(vec![
        ExpectedRequest::get(
            format!("/actions/sha256/{action_digest}"),
            ResponseSpec::ok_json(descriptor),
        )
        .header("accept-encoding", "identity"),
        ExpectedRequest::get(
            format!("/objects/sha256/{object_digest}"),
            ResponseSpec::ok_object(object.clone()),
        )
        .header("accept-encoding", "identity"),
    ]);
    let transport = HttpActionCacheTransport::new(server.endpoint(), None).expect("cache transport");
    let temp = tempfile::tempdir().expect("cache output root");
    let output_dir = temp.path().join("savepoint");
    std::fs::create_dir(&output_dir).expect("savepoint directory");

    let cached = transport
        .fetch(&record.action, &empty_manifest(), &output_dir)
        .expect("cache fetch")
        .expect("cache hit");

    assert_eq!(cached.record, record);
    assert_eq!(cached.result.outputs.len(), 1);
    let generated = Path::new(&cached.result.outputs[0].output_path);
    assert_eq!(generated.parent(), Some(output_dir.as_path()));
    assert_eq!(std::fs::read(generated).expect("generated output"), object);
    server.finish();
}

#[test]
fn http_fetch_rejects_corrupt_objects_without_materializing_outputs() {
    let object = b"cached object bytes".to_vec();
    let record = fixture_record(&object);
    let descriptor = descriptor_bytes(&record, &object);
    let action_digest = record.action.sha256();
    let object_digest = hash_bytes(&object);

    let wrong_size = b"short object".to_vec();
    let wrong_size_server = MockServer::start(vec![
        ExpectedRequest::get(
            format!("/actions/sha256/{action_digest}"),
            ResponseSpec::ok_json(descriptor.clone()),
        ),
        ExpectedRequest::get(
            format!("/objects/sha256/{object_digest}"),
            ResponseSpec::ok_object(wrong_size.clone()),
        ),
    ]);
    let wrong_size_transport =
        HttpActionCacheTransport::new(wrong_size_server.endpoint(), None).expect("cache transport");
    let wrong_size_temp = tempfile::tempdir().expect("cache output root");
    let wrong_size_output_dir = wrong_size_temp.path().join("savepoint");
    std::fs::create_dir(&wrong_size_output_dir).expect("savepoint directory");

    let wrong_size_error = wrong_size_transport
        .fetch(&record.action, &empty_manifest(), &wrong_size_output_dir)
        .expect_err("wrong-size object must fail");

    assert!(matches!(
        wrong_size_error,
        ActionCacheError::ObjectSizeMismatch {
            ref sha256,
            expected_bytes,
            actual_bytes,
        } if sha256 == &object_digest
            && expected_bytes == object.len() as u64
            && actual_bytes == wrong_size.len() as u64
    ));
    assert!(
        std::fs::read_dir(&wrong_size_output_dir)
            .expect("wrong-size savepoint contents")
            .next()
            .is_none()
    );
    wrong_size_server.finish();

    let wrong_digest = b"cached object bytez".to_vec();
    let wrong_digest_server = MockServer::start(vec![
        ExpectedRequest::get(
            format!("/actions/sha256/{action_digest}"),
            ResponseSpec::ok_json(descriptor),
        ),
        ExpectedRequest::get(
            format!("/objects/sha256/{object_digest}"),
            ResponseSpec::ok_object(wrong_digest.clone()),
        ),
    ]);
    let wrong_digest_transport =
        HttpActionCacheTransport::new(wrong_digest_server.endpoint(), None).expect("cache transport");
    let wrong_digest_temp = tempfile::tempdir().expect("cache output root");
    let wrong_digest_output_dir = wrong_digest_temp.path().join("savepoint");
    std::fs::create_dir(&wrong_digest_output_dir).expect("savepoint directory");

    let wrong_digest_error = wrong_digest_transport
        .fetch(&record.action, &empty_manifest(), &wrong_digest_output_dir)
        .expect_err("wrong-digest object must fail");

    assert!(matches!(
        wrong_digest_error,
        ActionCacheError::ObjectDigestMismatch {
            ref expected,
            ref actual,
        } if expected == &object_digest && actual == &hash_bytes(&wrong_digest)
    ));
    assert!(
        std::fs::read_dir(&wrong_digest_output_dir)
            .expect("wrong-digest savepoint contents")
            .next()
            .is_none()
    );
    wrong_digest_server.finish();
}

#[test]
fn http_fetch_treats_only_action_404_as_a_miss() {
    let record = fixture_record(b"unused");
    let miss_server = MockServer::start(vec![ExpectedRequest::get(
        format!("/actions/sha256/{}", record.action.sha256()),
        ResponseSpec::status(404),
    )]);
    let miss_transport = HttpActionCacheTransport::new(miss_server.endpoint(), None).expect("cache transport");
    let temp = tempfile::tempdir().expect("cache output root");
    let output_dir = temp.path().join("savepoint");
    std::fs::create_dir(&output_dir).expect("savepoint directory");

    assert!(
        miss_transport
            .fetch(&record.action, &empty_manifest(), &output_dir)
            .expect("404 cache miss")
            .is_none()
    );
    miss_server.finish();

    let failure_server = MockServer::start(vec![ExpectedRequest::get(
        format!("/actions/sha256/{}", record.action.sha256()),
        ResponseSpec::status(500),
    )]);
    let failure_transport = HttpActionCacheTransport::new(failure_server.endpoint(), None).expect("cache transport");
    let error = failure_transport
        .fetch(&record.action, &empty_manifest(), &output_dir)
        .expect_err("500 must be a hard cache failure");
    assert!(matches!(
        error,
        ActionCacheError::UnexpectedStatus {
            operation: "action fetch",
            status: 500
        }
    ));
    failure_server.finish();
}

#[test]
fn http_fetch_rejects_mismatched_action_before_requesting_objects() {
    let object = b"cached object bytes".to_vec();
    let requested = fixture_record(&object);
    let mismatched = fixture_record(&object);
    let server = MockServer::start(vec![ExpectedRequest::get(
        format!("/actions/sha256/{}", requested.action.sha256()),
        ResponseSpec::ok_json(descriptor_bytes(&mismatched, &object)),
    )]);
    let transport = HttpActionCacheTransport::new(server.endpoint(), None).expect("cache transport");
    let temp = tempfile::tempdir().expect("cache output root");
    let output_dir = temp.path().join("savepoint");
    std::fs::create_dir(&output_dir).expect("savepoint directory");

    let error = transport
        .fetch(&requested.action, &empty_manifest(), &output_dir)
        .expect_err("mismatched action must be rejected");

    assert!(matches!(error, ActionCacheError::InvalidDescriptor(_)));
    server.finish();
}

#[test]
fn http_fetch_rejects_wrong_descriptor_content_type_before_writing_outputs() {
    let object = b"cached object bytes".to_vec();
    let record = fixture_record(&object);
    let server = MockServer::start(vec![ExpectedRequest::get(
        format!("/actions/sha256/{}", record.action.sha256()),
        ResponseSpec {
            status: 200,
            content_type: Some("text/plain"),
            body: descriptor_bytes(&record, &object),
        },
    )]);
    let transport = HttpActionCacheTransport::new(server.endpoint(), None).expect("cache transport");
    let temp = tempfile::tempdir().expect("cache output root");
    let output_dir = temp.path().join("savepoint");
    std::fs::create_dir(&output_dir).expect("savepoint directory");

    let error = transport
        .fetch(&record.action, &empty_manifest(), &output_dir)
        .expect_err("wrong descriptor content type must fail");

    assert!(matches!(
        error,
        ActionCacheError::UnexpectedContentType {
            operation: "action fetch",
            expected: "application/json",
            ..
        }
    ));
    assert!(
        std::fs::read_dir(&output_dir)
            .expect("savepoint contents")
            .next()
            .is_none()
    );
    server.finish();
}

#[test]
fn http_store_publishes_objects_first_and_verifies_precondition_conflicts() {
    let object = b"immutable object bytes".to_vec();
    let record = fixture_record(&object);
    let object_digest = hash_bytes(&object);
    let action_digest = record.action.sha256();
    let descriptor = descriptor_bytes(&record, &object);
    let server = MockServer::start(vec![
        ExpectedRequest::put(
            format!("/objects/sha256/{object_digest}"),
            object.clone(),
            ResponseSpec::status(412),
        )
        .header("if-none-match", "*")
        .header("content-type", "application/octet-stream"),
        ExpectedRequest::get(
            format!("/objects/sha256/{object_digest}"),
            ResponseSpec::ok_object(object.clone()),
        ),
        ExpectedRequest::put(
            format!("/actions/sha256/{action_digest}"),
            descriptor.clone(),
            ResponseSpec::status(412),
        )
        .header("if-none-match", "*")
        .header("content-type", "application/json"),
        ExpectedRequest::get(
            format!("/actions/sha256/{action_digest}"),
            ResponseSpec::ok_json(descriptor),
        ),
    ]);
    let transport = HttpActionCacheTransport::new(server.endpoint(), None).expect("cache transport");
    let temp = tempfile::tempdir().expect("output root");
    let output_path = temp.path().join("output.bin");
    std::fs::write(&output_path, &object).expect("fixture output");

    transport
        .store(&record, &[output_path])
        .expect("idempotent immutable store");

    server.finish();
}

struct MockServer {
    endpoint: String,
    worker: JoinHandle<()>,
}

impl MockServer {
    fn start(expected: Vec<ExpectedRequest>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock cache");
        listener.set_nonblocking(true).expect("nonblocking mock cache");
        let address = listener.local_addr().expect("mock cache address");
        let worker = std::thread::spawn(move || {
            for expected_request in expected {
                let mut stream = accept_before(&listener, Instant::now() + Duration::from_secs(10));
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .expect("mock read timeout");
                let request = read_request(&stream);
                assert_eq!(request.method, expected_request.method);
                assert_eq!(request.path, expected_request.path);
                for (name, value) in expected_request.headers {
                    assert_eq!(request.headers.get(&name), Some(&value), "request header {name}");
                }
                if let Some(body) = expected_request.body {
                    assert_eq!(request.body, body);
                }
                write_response(&mut stream, expected_request.response);
            }
        });
        Self {
            endpoint: format!("http://{address}"),
            worker,
        }
    }

    fn endpoint(&self) -> &str {
        &self.endpoint
    }

    fn finish(self) {
        self.worker.join().expect("mock cache server");
    }
}

struct ExpectedRequest {
    method: &'static str,
    path: String,
    headers: BTreeMap<String, String>,
    body: Option<Vec<u8>>,
    response: ResponseSpec,
}

impl ExpectedRequest {
    fn get(path: String, response: ResponseSpec) -> Self {
        Self {
            method: "GET",
            path,
            headers: BTreeMap::new(),
            body: None,
            response,
        }
    }

    fn put(path: String, body: Vec<u8>, response: ResponseSpec) -> Self {
        Self {
            method: "PUT",
            path,
            headers: BTreeMap::new(),
            body: Some(body),
            response,
        }
    }

    fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.insert(name.to_string(), value.into());
        self
    }
}

struct ResponseSpec {
    status: u16,
    content_type: Option<&'static str>,
    body: Vec<u8>,
}

impl ResponseSpec {
    fn status(status: u16) -> Self {
        Self {
            status,
            content_type: None,
            body: Vec::new(),
        }
    }

    fn ok_json(body: Vec<u8>) -> Self {
        Self {
            status: 200,
            content_type: Some("application/json"),
            body,
        }
    }

    fn ok_object(body: Vec<u8>) -> Self {
        Self {
            status: 200,
            content_type: Some("application/octet-stream"),
            body,
        }
    }
}

struct ReceivedRequest {
    method: String,
    path: String,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

fn accept_before(listener: &TcpListener, deadline: Instant) -> TcpStream {
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                // BSD-derived hosts hand the accepted socket the listener's
                // non-blocking flag, which would make every read here report
                // that it would block instead of waiting for the request.
                stream.set_nonblocking(false).expect("blocking mock cache connection");
                return stream;
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < deadline, "mock cache request timed out");
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => panic!("mock cache accept failed: {error}"),
        }
    }
}

fn read_request(stream: &TcpStream) -> ReceivedRequest {
    let mut reader = BufReader::new(stream.try_clone().expect("clone mock stream"));
    let mut request_line = String::new();
    reader.read_line(&mut request_line).expect("read request line");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().expect("request method").to_string();
    let path = parts.next().expect("request path").to_string();
    let mut headers = BTreeMap::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).expect("read request header");
        if line == "\r\n" {
            break;
        }
        let (name, value) = line.trim_end().split_once(':').expect("request header");
        headers.insert(name.to_ascii_lowercase(), value.trim().to_string());
    }
    let content_length = headers
        .get("content-length")
        .map(|value| value.parse::<usize>().expect("content length"))
        .unwrap_or_default();
    let mut body = vec![0_u8; content_length];
    reader.read_exact(&mut body).expect("read request body");
    ReceivedRequest {
        method,
        path,
        headers,
        body,
    }
}

fn write_response(stream: &mut TcpStream, response: ResponseSpec) {
    let reason = match response.status {
        200 => "OK",
        201 => "Created",
        404 => "Not Found",
        412 => "Precondition Failed",
        500 => "Internal Server Error",
        status => panic!("unsupported mock status {status}"),
    };
    let mut headers = format!(
        "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        response.status,
        reason,
        response.body.len()
    );
    if let Some(content_type) = response.content_type {
        headers.push_str(&format!("Content-Type: {content_type}\r\n"));
    }
    headers.push_str("\r\n");
    stream.write_all(headers.as_bytes()).expect("write response headers");
    stream.write_all(&response.body).expect("write response body");
    stream.flush().expect("flush response");
}

fn _assert_cached_import_is_send(value: CachedImport) -> impl Send {
    value
}

#[test]
fn http_action_cache_tracks_hits_misses_stores_and_bytes() {
    let object = b"telemetry cached object".to_vec();
    let record = fixture_record(&object);
    let descriptor = descriptor_bytes(&record, &object);
    let action_digest = record.action.sha256();
    let object_digest = hash_bytes(&object);

    let temp = tempfile::tempdir().expect("tempdir");
    let local_obj_path = temp.path().join("local.obj");
    std::fs::write(&local_obj_path, &object).expect("write local object");
    let savepoint_dir = temp.path().join("savepoint");
    std::fs::create_dir(&savepoint_dir).expect("create savepoint");

    let server = MockServer::start(vec![
        ExpectedRequest::get(format!("/actions/sha256/{action_digest}"), ResponseSpec::status(404)),
        ExpectedRequest::put(
            format!("/objects/sha256/{object_digest}"),
            object.clone(),
            ResponseSpec::status(201),
        ),
        ExpectedRequest::put(
            format!("/actions/sha256/{action_digest}"),
            descriptor.clone(),
            ResponseSpec::status(201),
        ),
        ExpectedRequest::get(
            format!("/actions/sha256/{action_digest}"),
            ResponseSpec::ok_json(descriptor.clone()),
        ),
        ExpectedRequest::get(
            format!("/objects/sha256/{object_digest}"),
            ResponseSpec::ok_object(object.clone()),
        ),
    ]);

    let transport = HttpActionCacheTransport::new(server.endpoint(), None).expect("transport");
    assert!(
        transport
            .fetch(&record.action, &empty_manifest(), &savepoint_dir)
            .expect("miss")
            .is_none()
    );
    transport
        .store(&record, std::slice::from_ref(&local_obj_path))
        .expect("store");
    assert!(
        transport
            .fetch(&record.action, &empty_manifest(), &savepoint_dir)
            .expect("hit")
            .is_some()
    );

    let stats = transport.stats();
    assert_eq!(stats.misses, 1);
    assert_eq!(stats.hits, 1);
    assert_eq!(stats.stores, 1);
    assert_eq!(stats.bytes_uploaded, (object.len() + descriptor.len()) as u64);
    assert_eq!(stats.bytes_downloaded, (object.len() + descriptor.len()) as u64);
    assert!(stats.fetch_ms >= 0.0);
    assert!(stats.store_ms >= 0.0);
    server.finish();
}
