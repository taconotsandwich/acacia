use super::sha512;

#[test]
fn archive_identity_uses_sha512() {
    assert_eq!(
        sha512(b"abc"),
        "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a219\
         2992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
    );
}

#[cfg(unix)]
mod loopback {
    use std::{
        io::{Read, Write},
        net::{TcpListener, TcpStream},
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::{Duration, Instant},
    };

    use super::super::{DownloadRequest, ExpectedDigest, fetch, fetch_with_idle_timeout, sha512};
    use crate::{DownloadControl, DownloadError, archive};

    fn request<'a>(url: &'a str, sha512: &'a str) -> DownloadRequest<'a> {
        DownloadRequest {
            url,
            digest: ExpectedDigest::Sha512(sha512),
            allow_loopback_http: true,
            max_https_redirects: 0,
        }
    }

    fn wait_for_body_delay(stream: &mut TcpStream, delay: Duration) {
        stream.set_read_timeout(Some(delay)).unwrap();
        let error = stream.read(&mut [0]).unwrap_err();
        assert!(matches!(
            error.kind(),
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
        ));
    }

    fn read_request(stream: &mut TcpStream) {
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            assert!(request.len() < 16 * 1024, "HTTP request headers are too large");
            let mut byte = [0];
            stream.read_exact(&mut byte).expect("read HTTP request headers");
            request.push(byte[0]);
        }
    }

    #[test]
    fn download_read_polling_preserves_a_slow_response_and_its_checksum() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let directory = tempfile::tempdir().unwrap();
        let url = format!("http://{address}/archive.tar.gz");
        let digest = sha512(b"abcdef");
        std::thread::scope(|scope| {
            let server = scope.spawn(|| {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                read_request(&mut stream);
                stream
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nabc")
                    .unwrap();
                wait_for_body_delay(&mut stream, Duration::from_millis(250));
                stream.write_all(b"def").unwrap();
            });
            let downloaded = fetch(
                &request(&url, &digest),
                directory.path(),
                &DownloadControl::new("test archive", Some(Instant::now() + Duration::from_secs(5)), None),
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
        let url = format!("http://{}/archive.tar.gz", listener.local_addr().unwrap());
        let cancellation = Arc::new(AtomicBool::new(false));
        let control = DownloadControl::new(
            "test archive",
            Some(Instant::now() + Duration::from_secs(10)),
            Some(Arc::clone(&cancellation)),
        );
        std::thread::scope(|scope| {
            let server = scope.spawn(|| {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                read_request(&mut stream);
                stream
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\nConnection: close\r\n\r\nx")
                    .unwrap();
                wait_for_body_delay(&mut stream, Duration::from_millis(150));
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                cancellation.store(true, Ordering::Release);
                // The client must close its current socket; no detached downloader
                // may retain it after returning a cancellation result.
                while stream.read(&mut [0; 1024]).unwrap() != 0 {}
            });
            let error = fetch(&request(&url, ""), directory.path(), &control).expect_err("download must be canceled");
            assert!(
                matches!(error, DownloadError::Interrupted(ref failure)
            if failure.kind == acacia_process_supervisor::ProcessRunErrorKind::Canceled),
                "{error}"
            );
            assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
            server.join().unwrap();
        });
    }

    #[test]
    fn progressing_download_body_outlasts_the_idle_timeout() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let directory = tempfile::tempdir().unwrap();
        let url = format!("http://{}/archive.tar.gz", listener.local_addr().unwrap());
        let digest = sha512(b"abcdef");
        let idle = Duration::from_secs(1);
        std::thread::scope(|scope| {
            let server = scope.spawn(|| {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_nodelay(true).unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                read_request(&mut stream);
                stream
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\n")
                    .unwrap();
                // Every byte comes well within the idle timeout, the whole body
                // well after it.
                for byte in b"abcdef" {
                    wait_for_body_delay(&mut stream, Duration::from_millis(300));
                    stream.write_all(&[*byte]).unwrap();
                }
            });
            let started = Instant::now();
            let downloaded = fetch_with_idle_timeout(
                &request(&url, &digest),
                directory.path(),
                &DownloadControl::new("test archive", Some(Instant::now() + Duration::from_secs(10)), None),
                idle,
            )
            .expect("a body that keeps arriving must not time out");
            assert!(started.elapsed() > idle);
            assert_eq!(std::fs::read(downloaded.path()).unwrap(), b"abcdef");
            server.join().unwrap();
        });
    }

    #[test]
    fn stalled_download_body_times_out_after_the_idle_timeout() {
        let digest = sha512(b"abcdef");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let directory = tempfile::tempdir().unwrap();
        let url = format!("http://{}/archive.tar.gz", listener.local_addr().unwrap());
        let idle = Duration::from_secs(1);
        std::thread::scope(|scope| {
            let server = scope.spawn(|| {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                read_request(&mut stream);
                stream
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nabc")
                    .unwrap();
                // Send nothing more until the client gives up and closes the socket.
                while stream.read(&mut [0; 1024]).unwrap() != 0 {}
            });
            let started = Instant::now();
            let error = fetch_with_idle_timeout(
                &request(&url, &digest),
                directory.path(),
                &DownloadControl::new("test archive", Some(Instant::now() + Duration::from_secs(10)), None),
                idle,
            )
            .expect_err("a stalled body must time out");
            let elapsed = started.elapsed();
            let DownloadError::Io { source, .. } = &error else {
                panic!("{error:?}");
            };
            let cause = source.get_ref().and_then(|cause| cause.downcast_ref::<ureq::Error>());
            assert!(
                matches!(cause, Some(ureq::Error::Timeout(ureq::Timeout::RecvBody))),
                "{error:?}"
            );
            assert!(elapsed >= idle && elapsed < Duration::from_secs(5), "{elapsed:?}");
            server.join().unwrap();
        });
    }

    #[test]
    fn response_headers_slower_than_the_idle_timeout_still_arrive() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let directory = tempfile::tempdir().unwrap();
        let url = format!("http://{}/archive.tar.gz", listener.local_addr().unwrap());
        let digest = sha512(b"abcdef");
        let idle = Duration::from_secs(1);
        std::thread::scope(|scope| {
            let server = scope.spawn(|| {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                read_request(&mut stream);
                wait_for_body_delay(&mut stream, Duration::from_millis(1500));
                stream
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nabcdef")
                    .unwrap();
            });
            let downloaded = fetch_with_idle_timeout(
                &request(&url, &digest),
                directory.path(),
                &DownloadControl::new("test archive", Some(Instant::now() + Duration::from_secs(10)), None),
                idle,
            )
            .expect("the idle timeout must not bound the wait for response headers");
            assert_eq!(std::fs::read(downloaded.path()).unwrap(), b"abcdef");
            server.join().unwrap();
        });
    }

    #[test]
    fn expired_budget_rejects_extraction_before_creating_files() {
        let directory = tempfile::tempdir().unwrap();
        let error = archive::extract(
            &directory.path().join("not-opened.tar.gz"),
            archive::ArchiveFormat::TarGz,
            directory.path(),
            &DownloadControl::new("test archive", Some(Instant::now()), None),
        )
        .unwrap_err();
        assert!(
            matches!(error, DownloadError::Interrupted(ref failure)
        if failure.kind == acacia_process_supervisor::ProcessRunErrorKind::Deadline),
            "{error}"
        );
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
    }

    #[test]
    fn checksum_mismatch_rejects_and_leaves_no_archive_file() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let directory = tempfile::tempdir().unwrap();
        let url = format!("http://{}/archive.tar.gz", listener.local_addr().unwrap());
        let expected_sha512 = "0".repeat(128);
        std::thread::scope(|scope| {
            let server = scope.spawn(|| {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                read_request(&mut stream);
                stream
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nabcdef")
                    .unwrap();
            });
            let error = fetch(
                &request(&url, &expected_sha512),
                directory.path(),
                &DownloadControl::new("test archive", Some(Instant::now() + Duration::from_secs(5)), None),
            )
            .expect_err("mismatched SHA-512 must fail");
            assert!(
                matches!(error, DownloadError::ChecksumMismatch { ref expected, .. } if expected == &expected_sha512),
                "{error:?}"
            );
            assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
            server.join().unwrap();
        });
    }

    #[test]
    fn non_identity_content_encoding_returns_typed_variant() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let directory = tempfile::tempdir().unwrap();
        let url = format!("http://{}/archive.tar.gz", listener.local_addr().unwrap());
        let digest = sha512(b"abcdef");
        std::thread::scope(|scope| {
            let server = scope.spawn(|| {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                read_request(&mut stream);
                stream
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Encoding: zstd\r\n\
                          Content-Length: 6\r\nConnection: close\r\n\r\nabcdef",
                    )
                    .unwrap();
            });
            let error = fetch(
                &request(&url, &digest),
                directory.path(),
                &DownloadControl::new("test archive", Some(Instant::now() + Duration::from_secs(5)), None),
            )
            .expect_err("non-identity content encoding must fail");
            assert!(
                matches!(
                    &error,
                    DownloadError::UnexpectedContentEncoding { url: err_url, encoding }
                        if err_url == &url && encoding == "zstd"
                ),
                "{error:?}"
            );
            assert!(std::error::Error::source(&error).is_none());
            server.join().unwrap();
        });
    }

    #[test]
    fn connection_failure_preserves_ureq_error_source() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        let directory = tempfile::tempdir().unwrap();
        let url = format!("http://{address}/archive.tar.gz");
        let error = fetch(
            &request(&url, ""),
            directory.path(),
            &DownloadControl::new("test archive", Some(Instant::now() + Duration::from_secs(5)), None),
        )
        .expect_err("closed loopback port must fail");
        assert!(
            matches!(&error, DownloadError::Network { url: err_url, .. } if err_url == &url),
            "{error:?}"
        );
        let source = std::error::Error::source(&error).expect("ureq::Error source");
        assert!(source.downcast_ref::<ureq::Error>().is_some(), "{source:?}");
    }
}
