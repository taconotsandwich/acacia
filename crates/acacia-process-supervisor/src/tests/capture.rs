use std::io::{self, Read};

use super::{BoundedPipeCapture, CaptureEvent, CaptureStream, StreamCapture, mpsc, read_bounded_pipe};

#[test]
fn polling_reports_a_queued_reader_failure_and_keeps_the_captured_prefix() {
    let (sender, receiver) = mpsc::channel();
    sender
        .send(CaptureEvent {
            stream: CaptureStream::Stderr,
            capture: StreamCapture::failed(b"partial error".to_vec(), "reader refused"),
        })
        .unwrap();
    let mut capture = BoundedPipeCapture {
        receiver,
        stdout: None,
        stderr: None,
        readers: Vec::new(),
        channel_disconnected: false,
    };

    assert_eq!(
        capture.poll_issue("compiler").as_deref(),
        Some("compiler: child stderr capture failed: reader refused")
    );
    assert_eq!(capture.stderr.as_ref().unwrap().bytes, b"partial error");
}

struct FailingReader(usize);

impl Read for FailingReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0 += 1;
        match self.0 {
            1 => {
                buffer[..3].copy_from_slice(b"out");
                Ok(3)
            }
            2 => Err(io::Error::new(io::ErrorKind::PermissionDenied, "read refused")),
            _ => panic!("a non-interrupted read failure must stop capture"),
        }
    }
}

#[test]
fn a_non_interrupted_read_error_preserves_output_and_stops_reading() {
    let capture = read_bounded_pipe(FailingReader(0));
    assert_eq!(capture.bytes, b"out");
    assert!(!capture.overflowed);
    assert_eq!(capture.failure.as_deref(), Some("read child output pipe: read refused"));
}
