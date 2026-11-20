use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub(super) struct InterruptibleTcp {
    socket: TcpStream,
    closed: Arc<AtomicBool>,
}

impl InterruptibleTcp {
    pub(super) fn new(socket: TcpStream) -> io::Result<Self> {
        // shutdown does not interrupt a pending blocking send on every host.
        socket.set_nonblocking(true)?;
        Ok(Self {
            socket,
            closed: Arc::new(AtomicBool::new(false)),
        })
    }

    pub(super) fn try_clone(&self) -> io::Result<Self> {
        Ok(Self {
            socket: self.socket.try_clone()?,
            closed: Arc::clone(&self.closed),
        })
    }

    pub(super) fn shutdown(&self) -> io::Result<()> {
        self.closed.store(true, Ordering::Release);
        self.socket.shutdown(Shutdown::Both)
    }

    fn retry<T>(&self, mut operation: impl FnMut(&TcpStream) -> io::Result<T>) -> io::Result<T> {
        loop {
            if self.closed.load(Ordering::Acquire) {
                return Err(io::Error::new(
                    io::ErrorKind::ConnectionAborted,
                    "process socket closed",
                ));
            }
            match operation(&self.socket) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    std::thread::sleep(super::CANCEL_POLL);
                }
                result => return result,
            }
        }
    }
}

impl Read for InterruptibleTcp {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.retry(|mut socket| socket.read(buffer))
    }
}

impl Write for InterruptibleTcp {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.retry(|mut socket| socket.write(buffer))
    }

    fn flush(&mut self) -> io::Result<()> {
        self.retry(|mut socket| socket.flush())
    }
}
