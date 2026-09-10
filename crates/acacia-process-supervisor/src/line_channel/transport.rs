use std::io::{self, BufRead, BufReader, Read, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub(super) type Frame = (String, bool);

pub(super) struct Transport {
    send: Option<Sender<String>>,
    replies: Receiver<io::Result<Frame>>,
    worker: Option<JoinHandle<()>>,
}

impl Transport {
    pub(super) fn new(answers: Box<dyn Read + Send>, mut requests: Box<dyn Write + Send>) -> Self {
        let (send, incoming) = mpsc::channel::<String>();
        let (reply, replies) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let mut reader = BufReader::new(answers);
            while let Ok(frame) = incoming.recv() {
                let outcome = requests
                    .write_all(frame.as_bytes())
                    .and_then(|_| requests.flush())
                    .and_then(|_| read_one(&mut reader));
                let failed =
                    outcome.is_err() || outcome.as_ref().is_ok_and(|(line, _)| line.is_empty());
                if reply.send(outcome).is_err() || failed {
                    break;
                }
            }
        });
        Self {
            send: Some(send),
            replies,
            worker: Some(worker),
        }
    }

    pub(super) fn send(&self, frame: String) -> io::Result<()> {
        self.send
            .as_ref()
            .ok_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, "transport closed"))?
            .send(frame)
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "transport stopped"))
    }

    pub(super) fn receive(&self, timeout: Duration) -> Result<io::Result<Frame>, RecvTimeoutError> {
        self.replies.recv_timeout(timeout)
    }

    pub(super) fn close(&mut self) {
        self.send = None;
    }

    pub(super) fn join_until(&mut self, deadline: Instant) -> Result<(), String> {
        let Some(worker) = self.worker.take() else {
            return Ok(());
        };
        while !worker.is_finished() {
            if Instant::now() >= deadline {
                return Err("process transport worker remained blocked after cleanup".to_owned());
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        worker
            .join()
            .map_err(|_| "process transport worker panicked".to_owned())
    }
}

fn read_one(reader: &mut BufReader<Box<dyn Read + Send>>) -> io::Result<Frame> {
    let mut line = Vec::new();
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            break;
        }
        let count = available
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(available.len(), |index| index + 1);
        if count > super::MAX_LINE_FRAME_BYTES - line.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "process response frame exceeded the {}-byte limit",
                    super::MAX_LINE_FRAME_BYTES
                ),
            ));
        }
        line.extend_from_slice(&available[..count]);
        reader.consume(count);
        if line.last() == Some(&b'\n') {
            break;
        }
    }
    let complete = line.last() == Some(&b'\n');
    Ok((String::from_utf8_lossy(&line).into_owned(), complete))
}
