use std::sync::{Arc, Mutex, PoisonError};

use crate::api::{BindGroup, Buffer, BufferDescriptor, BufferUsages};
use crate::{FrameSlots, GpuDevice, GpuDeviceId, GpuError, MemoryIntent};

/// Copies of one streamed buffer kept at most: the one the CPU writes and two
/// the GPU may still read.
const COPIES: usize = 3;

/// Bytes the CPU may hand over every frame -- a pass's uniforms, a frame's
/// vertices -- kept in a few CPU-often copies, as [`FrameSlots`] hands them
/// out, so that each frame writes a copy the GPU is done with.
///
/// Each copy remembers what it holds. A frame whose bytes the copy it gets
/// already holds writes nothing, so data that does not change costs no
/// transfer, and data that does lands in place in host-visible memory instead
/// of being staged behind the frames still in flight.
///
/// Clones share the copies, so a render pass can keep one and hand a clone to
/// each frame's closure. The copies belong to the device that made them; a
/// write through another device starts over with copies of its own.
///
/// One streamed buffer serves one use per submission: a second use in the
/// same submission finds the copy the first one wrote still idle, since that
/// submission has not been made, and its write is staged behind the first use
/// instead of landing in place.
#[derive(Clone)]
pub struct StreamedBuffer {
    label: &'static str,
    usage: BufferUsages,
    copies: Arc<Mutex<Option<DeviceCopies>>>,
}

/// The copies of a streamed buffer and the device they belong to.
type DeviceCopies = (GpuDeviceId, FrameSlots<StreamedCopy>);

struct StreamedCopy {
    index: usize,
    generation: u64,
    buffer: Buffer,
    contents: Vec<u8>,
    /// The bind group made for `buffer`, dropped when the copy grows.
    bind_group: Option<BindGroup>,
}

impl StreamedBuffer {
    /// `usage` is what the buffer is bound as; the copies also take writes.
    pub fn new(label: &'static str, usage: BufferUsages) -> Self {
        Self {
            label,
            usage: usage | BufferUsages::COPY_DST,
            copies: Arc::default(),
        }
    }

    /// Picks the copy this frame uses, makes sure it holds `bytes`, and returns
    /// its buffer, which may be larger than `bytes`.
    ///
    /// `write` is called to put `bytes` at offset 0 of the buffer, and only
    /// when the copy does not already hold them. Recorded in the submission
    /// that reads the buffer, the write lands in place when that submission
    /// is made.
    pub fn write(
        &self,
        gpu: &GpuDevice,
        bytes: &[u8],
        write: impl FnOnce(&Buffer, &[u8]),
    ) -> Result<Buffer, GpuError> {
        self.stream(
            gpu,
            bytes,
            |buffer, bytes| {
                write(buffer, bytes);
                Ok(())
            },
            |copy| Ok(copy.buffer.clone()),
        )
    }

    /// Picks the copy this frame uses and makes sure it holds `bytes`, writing
    /// them through `gpu` right away when it does not, for data a frame hands
    /// over before its passes record. Returns the copy's buffer.
    pub fn upload(&self, gpu: &GpuDevice, bytes: &[u8]) -> Result<Buffer, GpuError> {
        self.stream(gpu, bytes, write_now(gpu), |copy| Ok(copy.buffer.clone()))
    }

    /// Upload and identify the selected copy for caches holding several bind
    /// groups over it. The index is stable within this stream and device; the
    /// generation changes when that copy grows. There are at most three indices.
    pub fn upload_indexed(
        &self,
        gpu: &GpuDevice,
        bytes: &[u8],
    ) -> Result<(Buffer, usize, u64), GpuError> {
        self.stream(gpu, bytes, write_now(gpu), |copy| {
            Ok((copy.buffer.clone(), copy.index, copy.generation))
        })
    }

    /// [`StreamedBuffer::upload`] for a buffer bound through a bind group:
    /// returns the bind group `bind` makes for the copy's buffer. A copy keeps
    /// its bind group until it grows, so a frame that finds its copy bound
    /// makes none.
    pub fn upload_bound(
        &self,
        gpu: &GpuDevice,
        bytes: &[u8],
        bind: impl FnOnce(&Buffer) -> Result<BindGroup, GpuError>,
    ) -> Result<BindGroup, GpuError> {
        self.stream(gpu, bytes, write_now(gpu), |copy| match &copy.bind_group {
            Some(bind_group) => Ok(bind_group.clone()),
            None => Ok(copy.bind_group.insert(bind(&copy.buffer)?).clone()),
        })
    }

    /// Picks the copy this frame uses, has `write` put `bytes` in it when it
    /// does not hold them yet, and hands it to `then`.
    fn stream<T>(
        &self,
        gpu: &GpuDevice,
        bytes: &[u8],
        write: impl FnOnce(&Buffer, &[u8]) -> Result<(), GpuError>,
        then: impl FnOnce(&mut StreamedCopy) -> Result<T, GpuError>,
    ) -> Result<T, GpuError> {
        let (label, usage) = (self.label, self.usage);
        let create = |index| {
            Ok(StreamedCopy {
                index,
                generation: 0,
                buffer: create_copy(gpu, label, usage, bytes.len(), 0)?,
                contents: Vec::new(),
                bind_group: None,
            })
        };
        let mut copies = self.copies.lock().unwrap_or_else(PoisonError::into_inner);
        let copies = match &mut *copies {
            Some((device, copies)) if *device == gpu.id() => {
                // Identical bytes remain read-only while earlier submissions use them.
                if copies.current_mut().contents != bytes {
                    let next = copies.iter().count();
                    copies.advance(|copy| gpu.buffer_idle(&copy.buffer), || create(next))?;
                }
                copies
            }
            slot => {
                &mut slot
                    .insert((gpu.id(), FrameSlots::new(create(0)?, COPIES)))
                    .1
            }
        };
        let copy = copies.current_mut();
        if copy.contents != bytes {
            let capacity = copy.buffer.size();
            if (bytes.len() as u64) > capacity {
                copy.buffer = create_copy(gpu, label, usage, bytes.len(), capacity)?;
                copy.bind_group = None;
                copy.generation = copy.generation.wrapping_add(1);
            }
            copy.contents.clear();
            if !bytes.is_empty() {
                write(&copy.buffer, bytes)?;
            }
            copy.contents.extend_from_slice(bytes);
        }
        then(copy)
    }
}

/// Writes at offset 0 through `gpu`, as a frame's data is before its passes.
fn write_now(gpu: &GpuDevice) -> impl FnOnce(&Buffer, &[u8]) -> Result<(), GpuError> + '_ {
    |buffer, bytes| gpu.write_buffer(buffer, 0, bytes).map(|_| ())
}

/// A [`StreamedBuffer`] for each use of a pass that streams one block per
/// level, view or draw, as many as each frame has.
///
/// Each use keeps copies of its own, so the uses of one submission all land
/// in place. Clones share the uses.
#[derive(Clone)]
pub struct StreamedBuffers {
    label: &'static str,
    usage: BufferUsages,
    uses: Arc<Mutex<Vec<StreamedBuffer>>>,
}

impl StreamedBuffers {
    /// `usage` is what each buffer is bound as.
    pub fn new(label: &'static str, usage: BufferUsages) -> Self {
        Self {
            label,
            usage,
            uses: Arc::default(),
        }
    }

    /// The streamed buffer of use `index`, made the first time it is asked
    /// for.
    pub fn get(&self, index: usize) -> StreamedBuffer {
        let mut uses = self.uses.lock().unwrap_or_else(PoisonError::into_inner);
        while uses.len() <= index {
            uses.push(StreamedBuffer::new(self.label, self.usage));
        }
        uses[index].clone()
    }
}

/// A copy that holds `needed` bytes. One that outgrows `old` bytes at least
/// doubles, so data that keeps growing reallocates rarely.
fn create_copy(
    gpu: &GpuDevice,
    label: &'static str,
    usage: BufferUsages,
    needed: usize,
    old: u64,
) -> Result<Buffer, GpuError> {
    let needed = (needed as u64).max(4).next_multiple_of(4);
    let size = if old == 0 {
        needed
    } else {
        needed.max(old * 2)
    };
    gpu.create_buffer_with_memory(
        &BufferDescriptor {
            label: Some(label),
            size,
            usage,
        },
        Some(MemoryIntent::CpuWriteOften),
    )
}

#[cfg(test)]
#[path = "tests/streamed_buffer/mod.rs"]
mod tests;
