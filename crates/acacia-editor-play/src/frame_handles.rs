//! The channel that hands the play child the memory of the shared textures it
//! presents into.
//!
//! The handles never travel on the message stream, where a buffered read
//! could swallow one. On Linux they are file descriptors over a socket pair
//! of their own. On macOS they are Mach send rights, sent to a port the child
//! gives the editor through a bootstrap name only this editor and child know,
//! as Chromium's rendezvous does; the editor takes that port only from the
//! child it spawned. Other platforms have no channel, so Play shows frames
//! through the ring's CPU copy there.

use std::io;
use std::process::Command;
use std::time::Duration;

pub use acacia_rhi::SharedTextureMemory;
use acacia_rhi::TextureUsages;

use crate::FrameDescriptor;

#[cfg(target_os = "linux")]
#[path = "frame_handles/linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "frame_handles/macos.rs"]
mod platform;

/// The variable that tells the child where its end of the channel is.
pub const FRAME_HANDLES_ENV: &str = "ACACIA_PLAY_FRAME_HANDLES";

/// The usages of the GPU texture behind each slot of a ring whose pixels live
/// on the GPU: the child copies its frames in, and the editor samples them and
/// reads them back. Both processes make the textures with exactly these.
pub const FRAME_SLOT_USAGE: TextureUsages = TextureUsages::TEXTURE_BINDING
    .union(TextureUsages::COPY_DST)
    .union(TextureUsages::COPY_SRC);

/// The most memories one message carries, the ring's slots.
const MAX_MEMORIES: usize = crate::frame_ring::FRAME_RING_SLOTS;
/// The most bytes of layout one message carries.
const MAX_PAYLOAD: usize = 16 * 1024;

/// The memory of the GPU textures behind the slots of one ring, in slot order,
/// as the editor exported it for the play child.
#[derive(Debug)]
pub struct SharedFrameSlots {
    pub descriptor: FrameDescriptor,
    pub memories: Vec<SharedTextureMemory>,
}

impl SharedFrameSlots {
    /// A second set of handles to the same memories, so they can be handed
    /// over once more while these are kept.
    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(Self {
            descriptor: self.descriptor,
            memories: self
                .memories
                .iter()
                .map(SharedTextureMemory::try_clone)
                .collect::<io::Result<_>>()?,
        })
    }
}

/// The editor's end, which sends each ring generation's slot memories.
#[derive(Debug)]
pub struct FrameHandleSender(
    #[cfg(any(target_os = "linux", target_os = "macos"))] platform::Sender,
);

/// The child's end, which takes the slot memories of a ring generation.
#[derive(Debug)]
pub struct FrameHandleReceiver(
    #[cfg(any(target_os = "linux", target_os = "macos"))] platform::Receiver,
);

impl FrameHandleSender {
    /// Prepares `command` to start a child that can take frame handles and
    /// returns the end that sends them. Call [`Self::spawned`] once the child
    /// runs.
    pub fn for_child(command: &mut Command) -> io::Result<Self> {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        return platform::Sender::for_child(command).map(Self);
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            let _ = command;
            Err(unsupported())
        }
    }

    /// Tells this end the child is running as process `pid`: it gives up the
    /// child's end of the channel and accepts handles only from that process.
    pub fn spawned(&mut self, pid: u32) {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.0.spawned(pid);
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        let _ = pid;
    }

    /// Sends `slots`, keeping this side's handles. Waits at most `timeout`
    /// for the child to be reachable.
    pub fn send(&mut self, slots: &SharedFrameSlots, timeout: Duration) -> io::Result<()> {
        let memories = &slots.memories;
        if memories.len() > MAX_MEMORIES {
            return Err(invalid(format!(
                "{} frame slots are more than a ring holds",
                memories.len()
            )));
        }
        let payload = encode(slots.descriptor, memories)?;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        return self.0.send(&payload, memories, timeout);
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            let _ = (payload, timeout);
            Err(unsupported())
        }
    }
}

impl FrameHandleReceiver {
    /// The end of the channel the editor gave this process, or `None` for a
    /// process started without one.
    pub fn from_env() -> io::Result<Option<Self>> {
        let Some(value) = std::env::var_os(FRAME_HANDLES_ENV) else {
            return Ok(None);
        };
        let value = value
            .into_string()
            .map_err(|_| invalid(format!("{FRAME_HANDLES_ENV} is not text")))?;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        return platform::Receiver::connect(&value).map(|receiver| Some(Self(receiver)));
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            let _ = value;
            Err(unsupported())
        }
    }

    /// Takes the slots sent for `descriptor`, dropping those of older
    /// generations, and waits at most `timeout` for them.
    pub fn receive(
        &mut self,
        descriptor: FrameDescriptor,
        timeout: Duration,
    ) -> io::Result<SharedFrameSlots> {
        descriptor
            .validate()
            .map_err(|error| invalid(error.to_string()))?;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        return self
            .0
            .receive(descriptor, timeout)
            .map(|memories| SharedFrameSlots {
                descriptor,
                memories,
            });
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            let _ = (descriptor, timeout);
            Err(unsupported())
        }
    }
}

/// A length-prefixed descriptor, the count, then each opaque layout behind
/// its length. Lengths are little-endian; handles travel beside the payload.
fn encode(descriptor: FrameDescriptor, memories: &[SharedTextureMemory]) -> io::Result<Vec<u8>> {
    descriptor
        .validate()
        .map_err(|error| invalid(error.to_string()))?;
    let descriptor = serde_json::to_vec(&descriptor).map_err(|error| invalid(error.to_string()))?;
    let mut payload = Vec::new();
    payload.extend_from_slice(&(descriptor.len() as u32).to_le_bytes());
    payload.extend_from_slice(&descriptor);
    payload.extend_from_slice(&(memories.len() as u32).to_le_bytes());
    for memory in memories {
        let length = u32::try_from(memory.layout.len())
            .map_err(|_| invalid("a frame slot layout is too long".to_string()))?;
        payload.extend_from_slice(&length.to_le_bytes());
        payload.extend_from_slice(&memory.layout);
    }
    if payload.len() > MAX_PAYLOAD {
        return Err(invalid(format!(
            "frame slot layouts of {} bytes do not fit one message",
            payload.len()
        )));
    }
    Ok(payload)
}

/// The descriptor and layouts of one message `encode` made.
#[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
fn decode(payload: &[u8]) -> io::Result<(FrameDescriptor, Vec<Vec<u8>>)> {
    let short = || invalid("a frame slot message ends early".to_string());
    let (length, rest) = payload.split_first_chunk::<4>().ok_or_else(short)?;
    let length = u32::from_le_bytes(*length) as usize;
    if rest.len() < length {
        return Err(short());
    }
    let (descriptor, rest) = rest.split_at(length);
    let descriptor: FrameDescriptor =
        serde_json::from_slice(descriptor).map_err(|error| invalid(error.to_string()))?;
    descriptor
        .validate()
        .map_err(|error| invalid(error.to_string()))?;
    let (count, mut rest) = rest.split_first_chunk::<4>().ok_or_else(short)?;
    let count = u32::from_le_bytes(*count) as usize;
    if count > MAX_MEMORIES {
        return Err(invalid(format!("a frame slot message names {count} slots")));
    }
    let mut layouts = Vec::with_capacity(count);
    for _ in 0..count {
        let (length, tail) = rest.split_first_chunk::<4>().ok_or_else(short)?;
        let length = u32::from_le_bytes(*length) as usize;
        if tail.len() < length {
            return Err(short());
        }
        let (layout, tail) = tail.split_at(length);
        layouts.push(layout.to_vec());
        rest = tail;
    }
    if !rest.is_empty() {
        return Err(invalid(
            "a frame slot message carries bytes past its layouts".to_string(),
        ));
    }
    Ok((descriptor, layouts))
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg_attr(any(target_os = "linux", target_os = "macos"), allow(dead_code))]
fn unsupported() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "this platform cannot hand frame textures to another process",
    )
}
