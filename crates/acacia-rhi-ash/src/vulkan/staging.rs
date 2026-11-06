use std::sync::{Arc, Mutex};

use acacia_rhi::{COPY_BUFFER_ALIGNMENT, MemoryIntent, RhiError, RhiResult};
use ash::vk;

use super::{
    allocation::Allocation,
    device::{DeviceOwner, lock},
    error::resource_error,
};

/// The most staging buffers a device keeps for reuse.
const MAX_POOLED_BUFFERS: usize = 16;
/// Staging buffers larger than this are released once their submission completes.
const MAX_POOLED_SIZE: u64 = 16 << 20;
/// The smallest staging buffer the pool allocates, so that small uploads of
/// any size can take turns with one buffer.
const MIN_POOLED_SIZE: u64 = 64 << 10;

pub(super) struct StagingBuffer {
    pub value: vk::Buffer,
    size: u64,
    allocation: Option<Allocation>,
    owner: Arc<DeviceOwner>,
}

impl StagingBuffer {
    pub fn new(owner: Arc<DeviceOwner>, size: u64) -> RhiResult<Self> {
        if size == 0 {
            return Err(RhiError::InvalidDescriptor {
                object: "Vulkan staging buffer",
                reason: "staging buffers must not be empty".to_string(),
            });
        }
        let create_info = vk::BufferCreateInfo::default()
            .size(size)
            .usage(vk::BufferUsageFlags::TRANSFER_SRC)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        // SAFETY: create_info is fully owned for this call and owner retains the logical device.
        let value = unsafe { owner.raw().create_buffer(&create_info, None) }
            .map_err(|error| resource_error("failed to create Vulkan staging buffer", error))?;
        let mut staging = Self {
            value,
            size,
            allocation: None,
            owner,
        };
        staging.allocation = Some(Allocation::for_buffer(
            &staging.owner,
            value,
            MemoryIntent::CpuWriteOnce,
            true,
        )?);
        staging.owner.transfers.staging_allocation(size);
        Ok(staging)
    }

    pub fn write(&self, offset: u64, data: &[u8]) -> RhiResult<()> {
        let offset = usize::try_from(offset).map_err(|_| RhiError::ResourceExhausted {
            reason: "Vulkan staging offset exceeds the host address range".to_string(),
        })?;
        // SAFETY: no submission is using a staging buffer that can be written: a new one has
        // never been submitted, and the pool takes one back only after its submission completed.
        unsafe { self.allocation().map()? }.write(offset, data)
    }

    fn allocation(&self) -> &Allocation {
        self.allocation
            .as_ref()
            .expect("staging allocation is bound")
    }
}

impl Drop for StagingBuffer {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns both handles; submission retirement ensures the
        // buffer is not pending, and Vulkan requires buffer destruction before memory release.
        unsafe {
            self.owner.raw().destroy_buffer(self.value, None);
        }
    }
}

/// Staging buffers whose submissions have completed, kept for later uploads.
#[derive(Default)]
pub(super) struct StagingPool {
    buffers: Mutex<Vec<StagingBuffer>>,
}

impl StagingPool {
    /// The smallest pooled buffer that holds `size` bytes, or a new one.
    pub fn acquire(&self, owner: &Arc<DeviceOwner>, size: u64) -> RhiResult<StagingBuffer> {
        if size == 0 {
            return Err(RhiError::InvalidDescriptor {
                object: "Vulkan staging buffer",
                reason: "staged uploads must not be empty".to_string(),
            });
        }
        let reused = {
            let mut buffers = lock(&self.buffers);
            buffers
                .iter()
                .enumerate()
                .filter(|(_, buffer)| buffer.size >= size)
                .min_by_key(|(_, buffer)| buffer.size)
                .map(|(index, _)| index)
                .map(|index| buffers.swap_remove(index))
        };
        match reused {
            Some(buffer) => Ok(buffer),
            None => StagingBuffer::new(Arc::clone(owner), pooled_size(size)),
        }
    }

    /// Takes back the staging buffers of a completed submission.
    pub fn recycle(&self, staging: Vec<StagingBuffer>) {
        let mut buffers = lock(&self.buffers);
        for buffer in staging {
            if buffers.len() == MAX_POOLED_BUFFERS {
                break;
            }
            if buffer.size <= MAX_POOLED_SIZE {
                buffers.push(buffer);
            }
        }
    }
}

/// The size to allocate for an upload of `size` bytes. Pooled sizes are
/// powers of two, so an upload that grows a little still fits the buffer the
/// previous one used.
fn pooled_size(size: u64) -> u64 {
    if size > MAX_POOLED_SIZE {
        size
    } else {
        size.next_power_of_two().max(MIN_POOLED_SIZE)
    }
}

/// The buffer writes of one submission, packed into a single staging buffer.
pub(super) struct PackedWrites {
    staging: Option<StagingBuffer>,
    offset: u64,
}

impl PackedWrites {
    /// Reserves staging for writes of the given lengths.
    pub fn reserve(
        pool: &StagingPool,
        owner: &Arc<DeviceOwner>,
        lengths: impl IntoIterator<Item = usize>,
    ) -> RhiResult<Self> {
        let size = packed_size(lengths)?;
        let staging = if size == 0 {
            None
        } else {
            Some(pool.acquire(owner, size)?)
        };
        Ok(Self { staging, offset: 0 })
    }

    /// Copies `data` into the next reserved span and returns where it landed.
    pub fn push(&mut self, data: &[u8]) -> RhiResult<(vk::Buffer, u64)> {
        let staging = self
            .staging
            .as_ref()
            .ok_or_else(|| RhiError::InvalidDescriptor {
                object: "Vulkan packed staging",
                reason: "a buffer write was recorded without reserved staging".to_string(),
            })?;
        let offset = self.offset;
        staging.write(offset, data)?;
        self.offset = aligned_end(offset, data.len())?;
        Ok((staging.value, offset))
    }

    pub fn into_staging(self) -> Option<StagingBuffer> {
        self.staging
    }
}

/// The staging bytes that writes of `lengths` take when each starts on a copy
/// alignment boundary. Empty writes take none.
fn packed_size(lengths: impl IntoIterator<Item = usize>) -> RhiResult<u64> {
    lengths
        .into_iter()
        .filter(|length| *length > 0)
        .try_fold(0, aligned_end)
}

fn aligned_end(offset: u64, length: usize) -> RhiResult<u64> {
    u64::try_from(length)
        .ok()
        .and_then(|length| offset.checked_add(length))
        .and_then(|end| end.checked_next_multiple_of(COPY_BUFFER_ALIGNMENT))
        .ok_or_else(|| RhiError::ResourceExhausted {
            reason: "Vulkan packed staging size overflowed".to_string(),
        })
}

#[cfg(test)]
#[path = "../tests/vulkan/staging/mod.rs"]
mod tests;
