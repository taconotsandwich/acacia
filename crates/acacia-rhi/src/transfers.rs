use std::sync::atomic::{AtomicU64, Ordering};

/// How a device has carried out the CPU writes submitted to it, totalled since
/// the device was opened.
///
/// A staged write is copied into staging memory and then by the GPU into its
/// destination; a direct write is applied by the CPU to the destination's own
/// memory. Texture writes are always staged. Staging allocations count the
/// staging buffers a backend had to allocate, not the ones it reused.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TransferStatistics {
    pub staged_buffer_writes: u64,
    pub staged_buffer_bytes: u64,
    pub direct_buffer_writes: u64,
    pub direct_buffer_bytes: u64,
    pub staged_texture_writes: u64,
    pub staged_texture_bytes: u64,
    pub staging_allocations: u64,
    pub staging_allocation_bytes: u64,
}

impl TransferStatistics {
    /// The transfers counted after `earlier` was taken from the same device.
    #[must_use]
    pub fn since(self, earlier: Self) -> Self {
        Self {
            staged_buffer_writes: self.staged_buffer_writes - earlier.staged_buffer_writes,
            staged_buffer_bytes: self.staged_buffer_bytes - earlier.staged_buffer_bytes,
            direct_buffer_writes: self.direct_buffer_writes - earlier.direct_buffer_writes,
            direct_buffer_bytes: self.direct_buffer_bytes - earlier.direct_buffer_bytes,
            staged_texture_writes: self.staged_texture_writes - earlier.staged_texture_writes,
            staged_texture_bytes: self.staged_texture_bytes - earlier.staged_texture_bytes,
            staging_allocations: self.staging_allocations - earlier.staging_allocations,
            staging_allocation_bytes: self.staging_allocation_bytes
                - earlier.staging_allocation_bytes,
        }
    }
}

/// The counters a backend keeps behind [`TransferStatistics`].
#[doc(hidden)]
#[derive(Debug, Default)]
pub struct TransferCounters {
    staged_buffer_writes: AtomicU64,
    staged_buffer_bytes: AtomicU64,
    direct_buffer_writes: AtomicU64,
    direct_buffer_bytes: AtomicU64,
    staged_texture_writes: AtomicU64,
    staged_texture_bytes: AtomicU64,
    staging_allocations: AtomicU64,
    staging_allocation_bytes: AtomicU64,
}

impl TransferCounters {
    pub fn staged_buffer_write(&self, bytes: u64) {
        self.staged_buffer_writes.fetch_add(1, Ordering::Relaxed);
        self.staged_buffer_bytes.fetch_add(bytes, Ordering::Relaxed);
    }

    pub fn direct_buffer_write(&self, bytes: u64) {
        self.direct_buffer_writes.fetch_add(1, Ordering::Relaxed);
        self.direct_buffer_bytes.fetch_add(bytes, Ordering::Relaxed);
    }

    pub fn staged_texture_write(&self, bytes: u64) {
        self.staged_texture_writes.fetch_add(1, Ordering::Relaxed);
        self.staged_texture_bytes
            .fetch_add(bytes, Ordering::Relaxed);
    }

    pub fn staging_allocation(&self, bytes: u64) {
        self.staging_allocations.fetch_add(1, Ordering::Relaxed);
        self.staging_allocation_bytes
            .fetch_add(bytes, Ordering::Relaxed);
    }

    #[must_use]
    pub fn snapshot(&self) -> TransferStatistics {
        TransferStatistics {
            staged_buffer_writes: self.staged_buffer_writes.load(Ordering::Relaxed),
            staged_buffer_bytes: self.staged_buffer_bytes.load(Ordering::Relaxed),
            direct_buffer_writes: self.direct_buffer_writes.load(Ordering::Relaxed),
            direct_buffer_bytes: self.direct_buffer_bytes.load(Ordering::Relaxed),
            staged_texture_writes: self.staged_texture_writes.load(Ordering::Relaxed),
            staged_texture_bytes: self.staged_texture_bytes.load(Ordering::Relaxed),
            staging_allocations: self.staging_allocations.load(Ordering::Relaxed),
            staging_allocation_bytes: self.staging_allocation_bytes.load(Ordering::Relaxed),
        }
    }
}
