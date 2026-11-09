//! Frame handles as Mach send rights.
//!
//! The editor checks in a bootstrap name made for one child and passes it in
//! the child's environment. The child looks the name up and sends a hello
//! carrying a send right to a port of its own. The editor takes that port
//! only when the kernel's audit trailer says the hello came from the child it
//! spawned, since any process of the user can look the name up. Each ring
//! generation then goes to the child's port as one message with the slots'
//! send rights.

use std::ffi::CString;
use std::io;
use std::mem::{offset_of, size_of};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use acacia_rhi::{MachSendRight, SharedMemoryHandle, SharedTextureMemory};
use mach2::bootstrap::{bootstrap_check_in, bootstrap_look_up, bootstrap_port};
use mach2::kern_return::KERN_SUCCESS;
use mach2::mach_port::{mach_port_allocate, mach_port_mod_refs};
use mach2::message::{
    MACH_MSG_PORT_DESCRIPTOR, MACH_MSG_SUCCESS, MACH_MSG_TRAILER_FORMAT_0, MACH_MSG_TYPE_COPY_SEND,
    MACH_MSG_TYPE_MAKE_SEND, MACH_MSG_TYPE_MOVE_SEND, MACH_MSGH_BITS, MACH_MSGH_BITS_COMPLEX,
    MACH_RCV_MSG, MACH_RCV_TIMED_OUT, MACH_RCV_TIMEOUT, MACH_RCV_TOO_LARGE, MACH_RCV_TRAILER_AUDIT,
    MACH_SEND_INVALID_DEST, MACH_SEND_MSG, MACH_SEND_TIMED_OUT, MACH_SEND_TIMEOUT, audit_token_t,
    mach_msg, mach_msg_audit_trailer_t, mach_msg_body_t, mach_msg_destroy, mach_msg_header_t,
    mach_msg_option_t, mach_msg_port_descriptor_t, mach_msg_return_t,
};
use mach2::port::{MACH_PORT_NULL, MACH_PORT_RIGHT_RECEIVE, mach_port_t};
use mach2::traps::mach_task_self;

use super::{FRAME_HANDLES_ENV, MAX_MEMORIES, MAX_PAYLOAD, decode, invalid};

const HELLO_ID: i32 = 0x4143_4801;
const SLOTS_ID: i32 = 0x4143_4802;
/// How long the child's hello may wait for room in the editor's queue.
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
/// How a received send right is described: `MACH_MSG_TYPE_PORT_SEND`.
const PORT_SEND: u8 = MACH_MSG_TYPE_MOVE_SEND as u8;
/// `MACH_RCV_TRAILER_TYPE(MACH_MSG_TRAILER_FORMAT_0) |
/// MACH_RCV_TRAILER_ELEMENTS(MACH_RCV_TRAILER_AUDIT)`.
const RECEIVE_AUDIT: mach_msg_option_t =
    (((MACH_MSG_TRAILER_FORMAT_0 & 0xf) << 28) | ((MACH_RCV_TRAILER_AUDIT & 0xf) << 24)) as i32;

#[link(name = "bsm")]
unsafe extern "C" {
    fn audit_token_to_pid(token: audit_token_t) -> i32;
}

#[repr(C)]
#[derive(Default)]
struct Hello {
    header: mach_msg_header_t,
    body: mach_msg_body_t,
    port: mach_msg_port_descriptor_t,
}

#[repr(C)]
#[derive(Default)]
struct ReceivedHello {
    hello: Hello,
    trailer: mach_msg_audit_trailer_t,
}

/// Every message names the most slots a ring holds; those past the count in
/// the payload are null.
#[repr(C)]
struct Slots {
    header: mach_msg_header_t,
    body: mach_msg_body_t,
    ports: [mach_msg_port_descriptor_t; MAX_MEMORIES],
    length: u32,
    payload: [u8; MAX_PAYLOAD],
}

#[repr(C)]
struct ReceivedSlots {
    slots: Slots,
    trailer: mach_msg_audit_trailer_t,
}

impl Slots {
    fn empty() -> Box<Self> {
        Box::new(Self {
            header: mach_msg_header_t::default(),
            body: mach_msg_body_t::default(),
            ports: [mach_msg_port_descriptor_t::new(MACH_PORT_NULL, MACH_MSG_TYPE_COPY_SEND);
                MAX_MEMORIES],
            length: 0,
            payload: [0; MAX_PAYLOAD],
        })
    }
}

#[derive(Debug)]
pub(super) struct Sender {
    /// The receive right checked in under the child's bootstrap name.
    service: ReceiveRight,
    child: Option<u32>,
    /// A send right to the child's port, once its hello came.
    child_port: Option<MachSendRight>,
}

impl Sender {
    pub(super) fn for_child(command: &mut Command) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let name = format!(
            "dev.acacia.editor.play-frames.{}.{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let c_name = CString::new(name.clone()).map_err(|error| invalid(error.to_string()))?;
        let mut service = MACH_PORT_NULL;
        // SAFETY: `bootstrap_port` is set by libSystem before any Rust code
        // runs, the name is a C string and `service` outlives the call.
        let status = unsafe { bootstrap_check_in(bootstrap_port, c_name.as_ptr(), &mut service) };
        if status != KERN_SUCCESS {
            return Err(io::Error::other(format!(
                "bootstrap_check_in failed with kern_return_t {status}"
            )));
        }
        command.env(FRAME_HANDLES_ENV, name);
        Ok(Self {
            service: ReceiveRight(service),
            child: None,
            child_port: None,
        })
    }

    pub(super) fn spawned(&mut self, pid: u32) {
        self.child = Some(pid);
    }

    pub(super) fn send(
        &mut self,
        payload: &[u8],
        memories: &[SharedTextureMemory],
        timeout: Duration,
    ) -> io::Result<()> {
        let deadline = Instant::now() + timeout;
        let child_port = match self.child_port.take() {
            Some(port) => port,
            None => self.await_hello(deadline)?,
        };
        let child_port = self.child_port.insert(child_port).as_raw();
        let mut message = Slots::empty();
        for (descriptor, memory) in message.ports.iter_mut().zip(memories) {
            let SharedMemoryHandle::MachPort(port) = &memory.handle else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "a frame slot on macOS is shared as a Mach port",
                ));
            };
            *descriptor = mach_msg_port_descriptor_t::new(port.as_raw(), MACH_MSG_TYPE_COPY_SEND);
        }
        message.length = payload.len() as u32;
        message.payload[..payload.len()].copy_from_slice(payload);
        let size = offset_of!(Slots, payload) + payload.len().next_multiple_of(4);
        message.header = mach_msg_header_t {
            msgh_bits: MACH_MSGH_BITS(MACH_MSG_TYPE_COPY_SEND, 0) | MACH_MSGH_BITS_COMPLEX,
            msgh_size: size as u32,
            msgh_remote_port: child_port,
            msgh_local_port: MACH_PORT_NULL,
            msgh_voucher_port: MACH_PORT_NULL,
            msgh_id: SLOTS_ID,
        };
        message.body.msgh_descriptor_count = MAX_MEMORIES as u32;
        // SAFETY: the message is a complete complex message of `size` bytes,
        // and every port it names is a send right this task holds.
        let status = unsafe {
            mach_msg(
                &mut message.header,
                MACH_SEND_MSG | MACH_SEND_TIMEOUT,
                size as u32,
                0,
                MACH_PORT_NULL,
                millis(deadline),
                MACH_PORT_NULL,
            )
        };
        match status {
            MACH_MSG_SUCCESS => Ok(()),
            MACH_SEND_TIMED_OUT => Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "the play child takes no frame slots",
            )),
            MACH_SEND_INVALID_DEST => {
                self.child_port = None;
                Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "the play child is gone",
                ))
            }
            status => Err(mach_error("mach_msg send", status)),
        }
    }

    /// The child's port, from the first hello the child this end spawned
    /// sends before `deadline`. A hello from any other process is dropped.
    fn await_hello(&self, deadline: Instant) -> io::Result<MachSendRight> {
        let Some(child) = self.child else {
            return Err(io::Error::other(
                "the frame handle channel was never given its child",
            ));
        };
        loop {
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "the play child never reached the frame handle channel",
                ));
            }
            let mut message = ReceivedHello::default();
            // SAFETY: the buffer holds a hello and the largest trailer, and
            // the receive right outlives the call.
            let status = unsafe {
                mach_msg(
                    &mut message.hello.header,
                    MACH_RCV_MSG | MACH_RCV_TIMEOUT | RECEIVE_AUDIT,
                    0,
                    size_of::<ReceivedHello>() as u32,
                    self.service.0,
                    millis(deadline),
                    MACH_PORT_NULL,
                )
            };
            match status {
                MACH_MSG_SUCCESS => {}
                // The kernel dropped a message too large to be a hello.
                MACH_RCV_TOO_LARGE => continue,
                MACH_RCV_TIMED_OUT => continue,
                status => return Err(mach_error("mach_msg receive", status)),
            }
            let hello = &message.hello;
            let well_formed = hello.header.msgh_id == HELLO_ID
                && hello.header.msgh_size as usize == size_of::<Hello>()
                && hello.header.msgh_bits & MACH_MSGH_BITS_COMPLEX != 0
                && hello.body.msgh_descriptor_count == 1
                && hello.port.type_ == MACH_MSG_PORT_DESCRIPTOR as u8
                && hello.port.disposition == PORT_SEND
                && message.trailer.msgh_trailer_size as usize
                    >= size_of::<mach_msg_audit_trailer_t>();
            // SAFETY: a token the kernel wrote into the trailer.
            let sender =
                well_formed.then(|| unsafe { audit_token_to_pid(message.trailer.msgh_audit) });
            if sender.is_some_and(|pid| u32::try_from(pid).ok() == Some(child)) {
                // SAFETY: the kernel moved one reference to this send right
                // into this task with the hello.
                return Ok(unsafe { MachSendRight::from_raw(message.hello.port.name) });
            }
            // SAFETY: a message just received, whose rights are released.
            unsafe { mach_msg_destroy(&mut message.hello.header) };
        }
    }
}

#[derive(Debug)]
pub(super) struct Receiver {
    port: ReceiveRight,
}

impl Receiver {
    /// Sends the editor a send right to a new port of this process, under
    /// the bootstrap name `value`, and returns that port.
    pub(super) fn connect(value: &str) -> io::Result<Self> {
        let c_name = CString::new(value).map_err(|error| invalid(error.to_string()))?;
        let mut service = MACH_PORT_NULL;
        // SAFETY: `bootstrap_port` is set by libSystem before any Rust code
        // runs, the name is a C string and `service` outlives the call.
        let status = unsafe { bootstrap_look_up(bootstrap_port, c_name.as_ptr(), &mut service) };
        if status != KERN_SUCCESS {
            return Err(io::Error::other(format!(
                "bootstrap_look_up of {value} failed with kern_return_t {status}"
            )));
        }
        // SAFETY: the look-up handed this task one reference to the send
        // right.
        let service = unsafe { MachSendRight::from_raw(service) };
        let mut port = MACH_PORT_NULL;
        // SAFETY: allocates a receive right into `port`, which outlives the
        // call.
        let status =
            unsafe { mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &mut port) };
        if status != KERN_SUCCESS {
            return Err(mach_error("mach_port_allocate", status));
        }
        let receiver = Self {
            port: ReceiveRight(port),
        };
        let mut hello = Hello {
            header: mach_msg_header_t {
                msgh_bits: MACH_MSGH_BITS(MACH_MSG_TYPE_COPY_SEND, 0) | MACH_MSGH_BITS_COMPLEX,
                msgh_size: size_of::<Hello>() as u32,
                msgh_remote_port: service.as_raw(),
                msgh_local_port: MACH_PORT_NULL,
                msgh_voucher_port: MACH_PORT_NULL,
                msgh_id: HELLO_ID,
            },
            body: mach_msg_body_t {
                msgh_descriptor_count: 1,
            },
            port: mach_msg_port_descriptor_t::new(port, MACH_MSG_TYPE_MAKE_SEND),
        };
        // SAFETY: the hello is a complete complex message, sent to a send
        // right this task holds and naming a receive right it holds.
        let status = unsafe {
            mach_msg(
                &mut hello.header,
                MACH_SEND_MSG | MACH_SEND_TIMEOUT,
                size_of::<Hello>() as u32,
                0,
                MACH_PORT_NULL,
                millis(Instant::now() + HELLO_TIMEOUT),
                MACH_PORT_NULL,
            )
        };
        if status != MACH_MSG_SUCCESS {
            return Err(mach_error("mach_msg hello", status));
        }
        Ok(receiver)
    }

    pub(super) fn receive(
        &mut self,
        descriptor: crate::FrameDescriptor,
        timeout: Duration,
    ) -> io::Result<Vec<SharedTextureMemory>> {
        let generation = descriptor.generation();
        let deadline = Instant::now() + timeout;
        loop {
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("the frame slots of ring generation {generation} did not arrive"),
                ));
            }
            let mut message = Box::new(ReceivedSlots {
                slots: *Slots::empty(),
                trailer: mach_msg_audit_trailer_t::default(),
            });
            // SAFETY: the buffer holds the largest slots message and trailer,
            // and the receive right outlives the call.
            let status = unsafe {
                mach_msg(
                    &mut message.slots.header,
                    MACH_RCV_MSG | MACH_RCV_TIMEOUT,
                    0,
                    size_of::<ReceivedSlots>() as u32,
                    self.port.0,
                    millis(deadline),
                    MACH_PORT_NULL,
                )
            };
            match status {
                MACH_MSG_SUCCESS => {}
                MACH_RCV_TIMED_OUT => continue,
                status => return Err(mach_error("mach_msg receive", status)),
            }
            let (sent, memories) = take_slots(&mut message.slots)?;
            if sent.generation() < generation {
                continue;
            }
            if sent != descriptor {
                return Err(invalid(format!(
                    "frame slot descriptor {sent:?} does not match {descriptor:?}"
                )));
            }
            return Ok(memories);
        }
    }
}

/// The descriptor and memories of a slots message just received. The rights
/// of a malformed message are released.
fn take_slots(
    message: &mut Slots,
) -> io::Result<(crate::FrameDescriptor, Vec<SharedTextureMemory>)> {
    let size = message.header.msgh_size as usize;
    let length = message.length as usize;
    let well_formed = message.header.msgh_id == SLOTS_ID
        && message.header.msgh_bits & MACH_MSGH_BITS_COMPLEX != 0
        && message.body.msgh_descriptor_count as usize == MAX_MEMORIES
        && message.ports.iter().all(|port| {
            port.type_ == MACH_MSG_PORT_DESCRIPTOR as u8
                && (port.name == MACH_PORT_NULL || port.disposition == PORT_SEND)
        })
        && length <= MAX_PAYLOAD
        && size >= offset_of!(Slots, payload) + length;
    if !well_formed {
        // SAFETY: a message just received, whose rights are released.
        unsafe { mach_msg_destroy(&mut message.header) };
        return Err(invalid(
            "a malformed frame slot message arrived".to_string(),
        ));
    }
    let rights = message
        .ports
        .iter()
        .filter(|port| port.name != MACH_PORT_NULL)
        // SAFETY: the well-formed check saw every non-null descriptor arrive
        // with the PORT_SEND disposition, so the kernel moved one send-right
        // reference into this task per name; each `MachSendRight` takes that
        // one reference and nothing else releases it.
        .map(|port| unsafe { MachSendRight::from_raw(port.name) })
        .collect::<Vec<_>>();
    let (descriptor, layouts) = decode(&message.payload[..length])?;
    if layouts.len() != rights.len() {
        return Err(invalid(format!(
            "a frame slot message names {} slots and carries {} handles",
            layouts.len(),
            rights.len()
        )));
    }
    let memories = layouts
        .into_iter()
        .zip(rights)
        .map(|(layout, port)| SharedTextureMemory {
            layout,
            handle: SharedMemoryHandle::MachPort(port),
        })
        .collect();
    Ok((descriptor, memories))
}

/// A receive right of this task, destroyed when dropped.
#[derive(Debug)]
struct ReceiveRight(mach_port_t);

impl Drop for ReceiveRight {
    fn drop(&mut self) {
        // SAFETY: the value owns this receive right in this task.
        unsafe {
            mach_port_mod_refs(mach_task_self(), self.0, MACH_PORT_RIGHT_RECEIVE, -1);
        }
    }
}

/// The milliseconds left until `deadline`, at least one.
fn millis(deadline: Instant) -> u32 {
    let left = deadline.saturating_duration_since(Instant::now());
    u32::try_from(left.as_millis().max(1)).unwrap_or(u32::MAX)
}

fn mach_error(operation: &str, status: mach_msg_return_t) -> io::Error {
    io::Error::other(format!("{operation} failed with {status:#x}"))
}
