use std::cell::Cell;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::marker::PhantomData;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use crate::mixer::cost::Stopwatch;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct IoCost {
    pub elapsed: Duration,
    pub calls: u64,
    pub bytes: u64,
    pub max_read_bytes: u64,
}

impl IoCost {
    pub(crate) fn add(&mut self, other: Self) {
        self.elapsed = self.elapsed.saturating_add(other.elapsed);
        self.calls = self.calls.saturating_add(other.calls);
        self.bytes = self.bytes.saturating_add(other.bytes);
        self.max_read_bytes = self.max_read_bytes.max(other.max_read_bytes);
    }
}

thread_local! {
    static CURRENT: Cell<Option<IoCost>> = const { Cell::new(None) };
}

/// Scopes file-call accounting to a decoder worker round. Reader buffers sit
/// outside MeasuredReader, so cache hits do not count as filesystem calls.
pub(crate) struct IoMeasure {
    previous: Option<IoCost>,
    finished: bool,
    thread: PhantomData<Rc<()>>,
}

impl IoMeasure {
    pub(crate) fn start() -> Self {
        Self {
            previous: CURRENT.replace(Some(IoCost::default())),
            finished: false,
            thread: PhantomData,
        }
    }

    pub(crate) fn finish(mut self) -> IoCost {
        self.restore()
    }

    fn restore(&mut self) -> IoCost {
        let measured = CURRENT.get().unwrap_or_default();
        let previous = self.previous.map(|mut previous| {
            previous.add(measured);
            previous
        });
        CURRENT.set(previous);
        self.finished = true;
        measured
    }
}

impl Drop for IoMeasure {
    fn drop(&mut self) {
        if !self.finished {
            self.restore();
        }
    }
}

fn measured<T>(
    operation: impl FnOnce() -> io::Result<T>,
    bytes: impl FnOnce(&T) -> u64,
) -> io::Result<T> {
    if CURRENT.get().is_none() {
        return operation();
    }
    let watch = Stopwatch::start();
    let result = operation();
    let elapsed = watch.elapsed();
    CURRENT.set(CURRENT.get().map(|mut cost| {
        let bytes = result.as_ref().map(bytes).unwrap_or(0);
        cost.add(IoCost {
            elapsed,
            calls: 1,
            bytes,
            max_read_bytes: bytes,
        });
        cost
    }));
    result
}

pub(super) struct MeasuredReader<T>(T);

impl MeasuredReader<File> {
    pub(super) fn open(path: &Path) -> io::Result<Self> {
        measured(|| File::open(path), |_| 0).map(Self)
    }
}

#[cfg(any(feature = "flac", feature = "mp3"))]
impl symphonia::core::io::MediaSource for MeasuredReader<File> {
    fn is_seekable(&self) -> bool {
        measured(|| self.0.metadata(), |_| 0).is_ok_and(|metadata| metadata.is_file())
    }

    fn byte_len(&self) -> Option<u64> {
        measured(|| self.0.metadata(), |_| 0)
            .ok()
            .map(|metadata| metadata.len())
    }
}

impl<T: Read> Read for MeasuredReader<T> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        measured(|| self.0.read(buffer), |count| *count as u64)
    }
}

impl<T: Seek> Seek for MeasuredReader<T> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        measured(|| self.0.seek(position), |_| 0)
    }
}

#[cfg(test)]
#[path = "../tests/stream/io.rs"]
mod tests;
