use std::io::{BufRead, BufReader, Read};
use std::net::{TcpListener, TcpStream};
#[cfg(unix)]
use std::process::Command;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
use std::time::Duration;

use super::LineChannel;

#[test]
#[cfg(unix)]
fn close_after_shutdown_exchange_sends_no_extra_frame_and_preserves_exit_status() {
    let mut command = Command::new("/bin/sh");
    command.arg("-c").arg(
        "IFS= read -r request; test \"$request\" = shutdown || exit 18; \
         printf 'bye\\n'; if IFS= read -r extra; then exit 19; fi; exit 7",
    );
    let mut channel = LineChannel::spawn(&mut command, Duration::from_secs(2)).unwrap();
    assert_eq!(
        channel.exchange("shutdown\n".to_owned()).unwrap(),
        ("bye\n".to_owned(), true)
    );
    let status = channel.close(None).unwrap().unwrap();
    assert_eq!(status.code(), Some(7));
    assert_eq!(channel.close(None).unwrap(), Some(status));
    assert!(channel.exchange("again\n".to_owned()).is_err());
}

#[test]
#[cfg(unix)]
fn final_partial_frame_is_returned_for_the_callers_protocol_validation() {
    let mut command = Command::new("/bin/sh");
    command
        .arg("-c")
        .arg("IFS= read -r request; printf 'partial'; exit 0");
    let mut channel = LineChannel::spawn(&mut command, Duration::from_secs(2)).unwrap();
    assert_eq!(
        channel.exchange("request\n".to_owned()).unwrap(),
        ("partial".to_owned(), false)
    );
    assert!(channel.close(None).unwrap().unwrap().success());
}

#[test]
fn unterminated_response_flood_is_bounded_and_retires_the_channel() {
    let mut channel = LineChannel::over_transport(
        std::io::repeat(b'x'),
        std::io::sink(),
        Duration::from_secs(2),
    );
    let failure = channel.exchange("request\n".to_owned()).unwrap_err();
    assert!(
        failure.contains("response frame exceeded the 16777216-byte limit"),
        "{failure}"
    );
    assert!(!failure.contains("cleanup failed"), "{failure}");
    assert_eq!(channel.exchange("retry\n".to_owned()).unwrap_err(), failure);
    assert!(channel.close(None).is_ok());
}

#[test]
fn socket_cancellation_closes_both_directions_and_joins_the_reader() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let canceled = Arc::new(AtomicBool::new(false));
    let trigger = canceled.clone();
    let peer = std::thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut reader = BufReader::new(socket);
        let mut request = String::new();
        reader.read_line(&mut request).unwrap();
        assert_eq!(request, "wait\n");
        trigger.store(true, Ordering::Release);
        assert_eq!(reader.read(&mut [0; 1]).unwrap(), 0);
    });
    let socket = TcpStream::connect(address).unwrap();
    let mut channel = LineChannel::over_socket(socket, Duration::from_secs(2)).unwrap();
    channel.set_cancellation(canceled);
    let failure = channel.exchange("wait\n".to_owned()).unwrap_err();
    assert!(failure.contains("canceled"), "{failure}");
    assert!(!failure.contains("cleanup failed"), "{failure}");
    assert!(channel.close(None).is_ok());
    peer.join().unwrap();
}

#[test]
fn socket_deadline_interrupts_a_blocked_writer_without_a_child_process() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let (release, wait) = mpsc::channel();
    let peer = std::thread::spawn(move || {
        let (_socket, _) = listener.accept().unwrap();
        wait.recv_timeout(Duration::from_secs(5)).unwrap();
    });
    let socket = TcpStream::connect(address).unwrap();
    let mut channel = LineChannel::over_socket(socket, Duration::from_millis(100)).unwrap();
    let failure = channel.exchange("x".repeat(16 * 1024 * 1024)).unwrap_err();
    release.send(()).unwrap();
    peer.join().unwrap();
    assert!(
        failure.contains("did not answer within 100 ms"),
        "{failure}"
    );
    assert!(!failure.contains("cleanup failed"), "{failure}");
    assert!(channel.close(None).is_ok());
}
