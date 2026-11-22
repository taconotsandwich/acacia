use super::{ControlGuard, spawn};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    sync::mpsc,
    thread::JoinHandle,
    time::Duration,
};

pub(super) fn round_trip(socket: &Path, request: &str) -> String {
    let mut stream = UnixStream::connect(socket).unwrap();
    stream.write_all(format!("{request}\n").as_bytes()).unwrap();
    stream.flush().unwrap();
    let mut reader = BufReader::new(stream);
    let mut reply = String::new();
    reader.read_line(&mut reply).unwrap();
    reply
}

pub(super) struct PendingShutdown {
    guard: ControlGuard,
    client: JoinHandle<String>,
    socket: PathBuf,
    _directory: tempfile::TempDir,
}

impl PendingShutdown {
    pub(super) fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let socket = directory.path().join("cancel.sock");
        let (entered, waiting) = mpsc::sync_channel(1);
        let guard = spawn(socket.clone(), move |_line, stop| {
            entered.send(()).unwrap();
            while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                std::thread::park_timeout(Duration::from_millis(5));
            }
            "cancelled".to_owned()
        })
        .unwrap();
        let client = std::thread::spawn({
            let socket = socket.clone();
            move || round_trip(&socket, "wait")
        });
        waiting
            .recv_timeout(Duration::from_secs(5))
            .expect("the handler accepts its request");
        Self {
            guard,
            client,
            socket,
            _directory: directory,
        }
    }

    pub(super) fn finish(self, close: impl FnOnce(ControlGuard)) {
        let (completed, completion) = mpsc::channel();
        let watchdog = std::thread::spawn(move || {
            if matches!(
                completion.recv_timeout(Duration::from_secs(30)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                eprintln!("control shutdown workload hang watchdog expired");
                std::process::abort();
            }
        });
        close(self.guard);
        assert_eq!(self.client.join().unwrap(), "");
        assert!(!self.socket.exists(), "shutdown removes the owned socket");
        let _ = completed.send(());
        watchdog.join().expect("control shutdown watchdog thread");
    }
}
