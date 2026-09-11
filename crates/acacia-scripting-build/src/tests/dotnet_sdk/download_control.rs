use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

use super::{fixture_resolved, DotnetSdkError};
use crate::DotnetSdkControl;

fn accept(listener: &TcpListener) -> TcpStream {
    listener.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false).unwrap();
                return stream;
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < deadline, "SDK download never connected");
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) => panic!("accept SDK request: {error}"),
        }
    }
}

fn read_request(stream: &mut TcpStream) {
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        assert!(
            request.len() < 16 * 1024,
            "SDK request headers are too large"
        );
        let mut byte = [0];
        stream
            .read_exact(&mut byte)
            .expect("read SDK request headers");
        request.push(byte[0]);
    }
}

#[test]
fn download_read_polling_preserves_a_slow_response_and_its_checksum() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let mut manifest = fixture_resolved();
    manifest.url = format!("http://{address}/sdk.tar.gz");
    manifest.sha512 = super::super::download::sha512(b"abcdef");
    std::thread::scope(|scope| {
        let server = scope.spawn(|| {
            let mut stream = accept(&listener);
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            read_request(&mut stream);
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nabc")
                .unwrap();
            std::thread::sleep(Duration::from_millis(250));
            stream.write_all(b"def").unwrap();
        });
        let downloaded = super::super::download::fetch(
            &manifest,
            directory.path(),
            &DotnetSdkControl {
                deadline: Some(Instant::now() + Duration::from_secs(5)),
                cancellation: None,
            },
        )
        .unwrap();
        assert_eq!(std::fs::read(downloaded.path()).unwrap(), b"abcdef");
        server.join().unwrap();
    });
}

#[test]
fn canceling_a_stalled_download_closes_the_socket_and_removes_partial_bytes() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let directory = tempfile::tempdir().unwrap();
    let mut manifest = fixture_resolved();
    manifest.url = format!("http://{}/sdk.tar.gz", listener.local_addr().unwrap());
    let cancellation = Arc::new(AtomicBool::new(false));
    let control = DotnetSdkControl {
        deadline: Some(Instant::now() + Duration::from_secs(10)),
        cancellation: Some(Arc::clone(&cancellation)),
    };
    std::thread::scope(|scope| {
        let server = scope.spawn(|| {
            let mut stream = accept(&listener);
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            read_request(&mut stream);
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\nConnection: close\r\n\r\nx")
                .unwrap();
            std::thread::sleep(Duration::from_millis(150));
            cancellation.store(true, Ordering::Release);
            // The client must close its current socket; no detached downloader
            // may retain it after returning a cancellation result.
            while stream.read(&mut [0; 1024]).unwrap() != 0 {}
        });
        let error = super::super::download::fetch(&manifest, directory.path(), &control)
            .err()
            .expect("download must be canceled");
        assert!(
            matches!(error, DotnetSdkError::Process(ref failure)
            if failure.kind == acacia_process_supervisor::ProcessRunErrorKind::Canceled),
            "{error}"
        );
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
        server.join().unwrap();
    });
}

#[test]
fn expired_budget_rejects_extraction_before_creating_files() {
    let directory = tempfile::tempdir().unwrap();
    let error = super::super::archive::extract(
        &directory.path().join("not-opened.tar.gz"),
        super::super::manifest::ArchiveFormat::TarGz,
        directory.path(),
        &DotnetSdkControl {
            deadline: Some(Instant::now()),
            cancellation: None,
        },
    )
    .unwrap_err();
    assert!(
        matches!(error, DotnetSdkError::Process(ref failure)
        if failure.kind == acacia_process_supervisor::ProcessRunErrorKind::Deadline),
        "{error}"
    );
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
}
