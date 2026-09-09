use std::{
    io::BufReader,
    net::TcpListener,
    time::{Duration, Instant},
};

pub fn run_packaged_player_tcp(port: u16) -> Result<(), String> {
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))
        .map_err(|error| format!("bind Player test transport: {error}"))?;
    serve_listener(listener, Instant::now() + Duration::from_secs(15))
}

fn serve_listener(listener: TcpListener, deadline: Instant) -> Result<(), String> {
    listener
        .set_nonblocking(true)
        .map_err(|error| error.to_string())?;
    let stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                return Err("Player test transport did not connect within 15 seconds".into());
            }
            Err(error) => return Err(format!("accept Player test transport: {error}")),
        }
    };
    drop(listener);
    stream
        .set_nonblocking(false)
        .map_err(|error| error.to_string())?;
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .map_err(|error| error.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(30)))
        .map_err(|error| error.to_string())?;
    let reader = stream.try_clone().map_err(|error| error.to_string())?;
    crate::worker::serve(
        BufReader::new(reader),
        stream,
        &mut super::PlayerWorker::remote().map_err(|error| error.to_string())?,
    )
    .map_err(|error| format!("serve Player test transport: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_test::{
        EvidenceRequest, EvidenceResponse, WorkerRequest, WorkerRequestEnvelope, WorkerResponse,
        WorkerResponseEnvelope,
    };
    use std::io::{BufRead, Write};

    #[test]
    fn remote_player_serves_chunked_baselines_and_shutdown_on_real_tcp() {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let client = std::thread::spawn(move || {
            let mut stream = std::net::TcpStream::connect(address).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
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
                serde_json::to_writer(
                    &mut stream,
                    &WorkerRequestEnvelope {
                        id: id as u64,
                        request,
                    },
                )
                .unwrap();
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
        serve_listener(listener, Instant::now() + Duration::from_secs(5)).unwrap();
        client.join().unwrap();
    }

    #[test]
    fn expired_connection_budget_releases_the_listener() {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        assert!(serve_listener(listener, Instant::now())
            .unwrap_err()
            .contains("did not connect"));
        assert!(std::net::TcpStream::connect(address).is_err());
    }
}
