//! Frame handles as file descriptors over a socket pair of their own.
//!
//! The pair is a sequenced-packet one, so each generation is one message and
//! its descriptors arrive with it. The child inherits only its end: the pair
//! is close-on-exec, and the child's end is opened just for the exec.

use std::io::{self, IoSlice, IoSliceMut};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::time::{Duration, Instant};

use acacia_rhi::{SharedMemoryHandle, SharedTextureMemory};
use rustix::io::{Errno, FdFlags};
use rustix::net::sockopt::{self, Timeout};
use rustix::net::{
    AddressFamily, RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags,
    SendAncillaryBuffer, SendAncillaryMessage, SendFlags, SocketFlags, SocketType,
};

use super::{FRAME_HANDLES_ENV, MAX_MEMORIES, MAX_PAYLOAD, decode, invalid};

#[derive(Debug)]
pub(super) struct Sender {
    socket: OwnedFd,
    /// The child's end, held until the child is spawned with it.
    child_end: Option<OwnedFd>,
}

impl Sender {
    pub(super) fn for_child(command: &mut Command) -> io::Result<Self> {
        let (ours, theirs) = rustix::net::socketpair(
            AddressFamily::UNIX,
            SocketType::SEQPACKET,
            SocketFlags::CLOEXEC,
            None,
        )?;
        // The child's standard streams are placed on 0 to 2 before the exec,
        // so its end must sit above them.
        let theirs = if theirs.as_raw_fd() <= 2 {
            rustix::io::fcntl_dupfd_cloexec(&theirs, 3)?
        } else {
            theirs
        };
        let fd = theirs.as_raw_fd();
        command.env(FRAME_HANDLES_ENV, fd.to_string());
        // SAFETY: the hook runs in the forked child before the exec and only
        // calls fcntl, which is async-signal-safe. The descriptor is open
        // there, because this side holds it until the child is spawned.
        unsafe {
            command.pre_exec(move || {
                rustix::io::fcntl_setfd(BorrowedFd::borrow_raw(fd), FdFlags::empty())?;
                Ok(())
            });
        }
        Ok(Self {
            socket: ours,
            child_end: Some(theirs),
        })
    }

    pub(super) fn spawned(&mut self, _pid: u32) {
        self.child_end = None;
    }

    pub(super) fn send(
        &mut self,
        payload: &[u8],
        memories: &[SharedTextureMemory],
        timeout: Duration,
    ) -> io::Result<()> {
        let fds = memories
            .iter()
            .map(|memory| match &memory.handle {
                SharedMemoryHandle::Fd(fd) => fd.as_fd(),
            })
            .collect::<Vec<_>>();
        let mut space = vec![MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MAX_MEMORIES))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        if !fds.is_empty() && !control.push(SendAncillaryMessage::ScmRights(&fds)) {
            return Err(invalid(
                "frame slot handles do not fit one message".to_string(),
            ));
        }
        sockopt::set_socket_timeout(&self.socket, Timeout::Send, Some(whole_millis(timeout)))?;
        let sent = loop {
            match rustix::net::sendmsg(
                &self.socket,
                &[IoSlice::new(payload)],
                &mut control,
                SendFlags::NOSIGNAL,
            ) {
                Err(Errno::INTR) => continue,
                Err(Errno::AGAIN) => {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "the play child takes no frame slots",
                    ));
                }
                result => break result?,
            }
        };
        if sent != payload.len() {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "a frame slot message went out cut short",
            ));
        }
        Ok(())
    }
}

#[derive(Debug)]
pub(super) struct Receiver {
    socket: OwnedFd,
}

impl Receiver {
    /// Takes the descriptor `value` names, which the editor left open for
    /// this process, once it is checked to be the channel's socket.
    pub(super) fn connect(value: &str) -> io::Result<Self> {
        let fd: RawFd =
            value.parse().ok().filter(|fd| *fd > 2).ok_or_else(|| {
                invalid(format!("{FRAME_HANDLES_ENV} names no descriptor: {value}"))
            })?;
        // SAFETY: the check reads the descriptor without taking it.
        let borrowed = unsafe { BorrowedFd::borrow_raw(fd) };
        if sockopt::socket_type(borrowed)? != SocketType::SEQPACKET {
            return Err(invalid(format!(
                "descriptor {fd} is not the frame handle channel"
            )));
        }
        // SAFETY: the editor opened this descriptor for this process alone,
        // and nothing else here owns it.
        let socket = unsafe { OwnedFd::from_raw_fd(fd) };
        // Processes this one starts do not inherit it.
        rustix::io::fcntl_setfd(&socket, FdFlags::CLOEXEC)?;
        Ok(Self { socket })
    }

    pub(super) fn receive(
        &mut self,
        descriptor: crate::FrameDescriptor,
        timeout: Duration,
    ) -> io::Result<Vec<SharedTextureMemory>> {
        let generation = descriptor.generation();
        let deadline = Instant::now() + timeout;
        let mut payload = vec![0; MAX_PAYLOAD];
        let mut space = vec![MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MAX_MEMORIES))];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(timed_out(generation));
            }
            sockopt::set_socket_timeout(&self.socket, Timeout::Recv, Some(whole_millis(left)))?;
            let mut control = RecvAncillaryBuffer::new(&mut space);
            let received = match rustix::net::recvmsg(
                &self.socket,
                &mut [IoSliceMut::new(&mut payload)],
                &mut control,
                RecvFlags::CMSG_CLOEXEC,
            ) {
                Err(Errno::INTR) => continue,
                Err(Errno::AGAIN) => return Err(timed_out(generation)),
                result => result?,
            };
            // Taken before any check, so every descriptor received is owned
            // and closed with a message that is refused.
            let fds = control
                .drain()
                .filter_map(|message| match message {
                    RecvAncillaryMessage::ScmRights(fds) => Some(fds),
                    _ => None,
                })
                .flatten()
                .collect::<Vec<_>>();
            if received.bytes == 0 && fds.is_empty() {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "the editor closed the frame handle channel",
                ));
            }
            if received
                .flags
                .intersects(ReturnFlags::TRUNC | ReturnFlags::CTRUNC)
            {
                return Err(invalid(
                    "a frame slot message arrived cut short".to_string(),
                ));
            }
            let (sent, layouts) = decode(&payload[..received.bytes])?;
            if layouts.len() != fds.len() {
                return Err(invalid(format!(
                    "a frame slot message names {} slots and carries {} handles",
                    layouts.len(),
                    fds.len()
                )));
            }
            if sent.generation() < generation {
                continue;
            }
            if sent != descriptor {
                return Err(invalid(format!(
                    "frame slot descriptor {sent:?} does not match {descriptor:?}"
                )));
            }
            return Ok(layouts
                .into_iter()
                .zip(fds)
                .map(|(layout, fd)| SharedTextureMemory {
                    layout,
                    handle: SharedMemoryHandle::Fd(fd),
                })
                .collect());
        }
    }
}

fn timed_out(generation: u64) -> io::Error {
    io::Error::new(
        io::ErrorKind::TimedOut,
        format!("the frame slots of ring generation {generation} did not arrive"),
    )
}

/// `duration` rounded up to whole milliseconds and never zero, which a socket
/// timeout reads as none.
fn whole_millis(duration: Duration) -> Duration {
    let millis = duration.as_millis().saturating_add(1);
    Duration::from_millis(u64::try_from(millis).unwrap_or(u64::MAX))
}
