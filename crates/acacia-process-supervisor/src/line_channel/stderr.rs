//! The standard error of a channel's child, read as whole lines while the
//! child runs.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
#[cfg(unix)]
use std::net::Shutdown;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::LineChannelCleanupError;

#[cfg(test)]
#[path = "../tests/stderr_lines.rs"]
mod tests;

/// The longest piece of a child's standard error read as one line. A longer
/// line arrives in pieces of this size.
pub const MAX_STDERR_LINE_BYTES: usize = 64 * 1024;

/// The most lines held for a caller that does not take them. Past it the
/// oldest go first.
pub const MAX_STDERR_LINES: usize = 4096;

/// What a child wrote to its standard error, as [`LineChannel`](super::LineChannel)
/// hands it over.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct StderrLines {
    /// The lines in the order the child wrote them, without their line ends.
    pub lines: Vec<String>,
    /// How many lines before these were let go of because nobody took them.
    pub discarded: u64,
}

#[derive(Debug, Default)]
struct Held {
    lines: VecDeque<String>,
    discarded: u64,
}

/// The lines read and not taken yet, shared by the reader and the channel.
#[derive(Clone, Debug, Default)]
pub(super) struct HeldLines(Arc<Mutex<Held>>);

impl HeldLines {
    fn push(&self, line: String) {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if held.lines.len() == MAX_STDERR_LINES {
            held.lines.pop_front();
            held.discarded += 1;
        }
        held.lines.push_back(line);
    }

    pub(super) fn take(&self) -> StderrLines {
        let held = std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner));
        StderrLines {
            lines: held.lines.into(),
            discarded: held.discarded,
        }
    }
}

/// The thread that reads the lines, and what ends it.
pub(super) struct StderrReader {
    held: HeldLines,
    worker: Option<JoinHandle<()>>,
    /// The child's end of the socket. Every process that inherited it writes
    /// to the same one, so closing it for writing ends the stream for all of
    /// them once the lines already in it are read.
    #[cfg(unix)]
    childs_end: UnixStream,
}

impl StderrReader {
    #[cfg(unix)]
    pub(super) fn start(ours: UnixStream, childs_end: UnixStream) -> Self {
        let held = HeldLines::default();
        Self {
            worker: Some(read_on_a_thread(ours, held.clone())),
            held,
            childs_end,
        }
    }

    /// Read `pipe`, which the containment ends with the last process that
    /// holds it.
    #[cfg(not(unix))]
    pub(super) fn start(pipe: std::process::ChildStderr) -> Self {
        let held = HeldLines::default();
        Self {
            worker: Some(read_on_a_thread(pipe, held.clone())),
            held,
        }
    }

    pub(super) fn take(&self) -> StderrLines {
        self.held.take()
    }

    /// Read what the ended child left behind, and end the reader, whoever
    /// else still holds the child's standard error.
    pub(super) fn finish_until(&mut self, deadline: Instant) -> Result<(), LineChannelCleanupError> {
        #[cfg(unix)]
        let _ = self.childs_end.shutdown(Shutdown::Write);
        let Some(worker) = self.worker.take() else {
            return Ok(());
        };
        while !worker.is_finished() {
            if Instant::now() >= deadline {
                return Err(LineChannelCleanupError::StderrReaderBlocked);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        worker.join().map_err(|_| LineChannelCleanupError::StderrReaderPanicked)
    }
}

fn read_on_a_thread(source: impl Read + Send + 'static, held: HeldLines) -> JoinHandle<()> {
    std::thread::spawn(move || read_lines(source, std::io::stderr(), &held))
}

/// Pass every line of `source` on to `echo` and hold it, until the stream
/// ends.
pub(super) fn read_lines(source: impl Read, mut echo: impl Write, held: &HeldLines) {
    let mut source = BufReader::new(source);
    let mut line = Vec::new();
    loop {
        line.clear();
        // A stream that fails has ended too, and what was read of its last
        // line is still in `line`.
        let _ = source
            .by_ref()
            .take(MAX_STDERR_LINE_BYTES as u64)
            .read_until(b'\n', &mut line);
        if line.is_empty() {
            return;
        }
        if line.last() != Some(&b'\n') {
            line.push(b'\n');
        }
        // Nobody may be reading this process's own standard error, and the
        // child's lines are still to be read then.
        let _ = echo.write_all(&line);
        let text = String::from_utf8_lossy(&line);
        let text = text.trim_end_matches(['\n', '\r']);
        held.push(text.to_owned());
    }
}
