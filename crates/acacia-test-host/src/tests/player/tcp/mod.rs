use super::*;
use acacia_test::{
    EvidenceRequest, EvidenceResponse, WorkerRequest, WorkerRequestEnvelope, WorkerResponse, WorkerResponseEnvelope,
};
use std::io::{BufRead, Write};

#[test]
fn remote_player_serves_chunked_baselines_and_shutdown_on_real_tcp() {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let client = std::thread::spawn(move || {
        let mut stream = std::net::TcpStream::connect(address).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let path = "/project/tests/baselines/case/state.json";
        let requests = [
            WorkerRequest::Evidence(EvidenceRequest::Write {
                path: path.into(),
                offset: 0,
                bytes: b"hel".to_vec(),
            }),
            WorkerRequest::Evidence(EvidenceRequest::Write {
                path: path.into(),
                offset: 3,
                bytes: b"lo".to_vec(),
            }),
            WorkerRequest::Evidence(EvidenceRequest::Read {
                path: path.into(),
                offset: 0,
            }),
            WorkerRequest::Shutdown,
        ];
        for (id, request) in requests.into_iter().enumerate() {
            serde_json::to_writer(&mut stream, &WorkerRequestEnvelope { id: id as u64, request }).unwrap();
            stream.write_all(b"\n").unwrap();
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let response: WorkerResponseEnvelope = serde_json::from_str(&line).unwrap();
            assert_eq!(response.id, Some(id as u64));
            match (id, response.response) {
                (0 | 1, WorkerResponse::Evidence(Ok(EvidenceResponse::Written))) => {}
                (2, WorkerResponse::Evidence(Ok(EvidenceResponse::Chunk { bytes, eof }))) => {
                    assert_eq!(bytes, b"hello");
                    assert!(eof);
                }
                (3, WorkerResponse::Stopped(Ok(()))) => {}
                (_, response) => panic!("unexpected response: {response:?}"),
            }
        }
        assert_eq!(reader.read_line(&mut String::new()).unwrap(), 0);
    });
    serve_listener(
        listener,
        Instant::now() + Duration::from_secs(5),
        None,
        LaunchValues::default(),
    )
    .unwrap();
    client.join().unwrap();
}

#[test]
fn expired_connection_budget_releases_the_listener() {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = listener.local_addr().unwrap();
    assert!(matches!(
        serve_listener(listener, Instant::now(), None, LaunchValues::default()),
        Err(PackagedPlayerError::AcceptTimeout { .. })
    ));
    assert!(std::net::TcpStream::connect(address).is_err());
}

#[test]
fn serve_listener_boots_the_remote_player_with_its_launch_values() {
    let data = tempfile::tempdir().unwrap();
    super::super::tests::write_minimal_data_dir(data.path());
    let mut launch_values = LaunchValues::default();
    acacia_app::engine::LaunchValuesState::of_mut(&mut launch_values).set(
        acacia_app::engine::LaunchKey::new("data.dir").unwrap(),
        data.path().to_str().unwrap(),
    );
    let project = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let project_root = project.path().to_owned();
    let mut stream = std::net::TcpStream::connect(address).unwrap();
    let client = std::thread::spawn(move || {
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let requests = [
            WorkerRequest::Session(acacia_test::TestSessionRequest::Discover {
                project_root,
                gpu_adapter: None,
            }),
            WorkerRequest::Shutdown,
        ];
        for (id, request) in requests.into_iter().enumerate() {
            serde_json::to_writer(&mut stream, &WorkerRequestEnvelope { id: id as u64, request }).unwrap();
            stream.write_all(b"\n").unwrap();
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let response: WorkerResponseEnvelope = serde_json::from_str(&line).unwrap();
            match (id, response.response) {
                (0, WorkerResponse::Session(Ok(acacia_test::TestSessionResponse::Discovered { .. }))) => {}
                (1, WorkerResponse::Stopped(Ok(()))) => {}
                (_, other) => panic!("unexpected TCP response: {other:?}"),
            }
        }
    });
    serve_listener(listener, Instant::now() + Duration::from_secs(5), None, launch_values).unwrap();
    client.join().unwrap();
}
