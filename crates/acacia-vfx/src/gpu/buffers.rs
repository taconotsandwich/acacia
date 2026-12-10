//! GPU particle storage: one particle pool's buffers, their sizes, and the
//! warm/cool pool that recycles them.
//!
//! A [`ParticlePool`] holds the device side of one particle buffer: an
//! emitter's own particles or one sub-emitter's. The buffer handles are real
//! [`acacia_gpu::api::Buffer`]s, so allocation only runs with a device; the
//! sizing math and the pool's reuse are pure and unit-tested.

use std::collections::HashMap;
use std::sync::Arc;

use acacia_gpu::{GpuDevice, GpuError};
use acacia_render::keyed_sort::KeyedSortLayout;

use super::program::{DEAD_LIST_BASE, INDIRECT_ARGS_SIZE, PARTICLE_STRIDE};
use crate::buffer::TRAIL_SAMPLES;

/// Bytes of one recorded trail sample (`vec4<f32>`).
const TRAIL_SAMPLE_SIZE: u64 = 16;

/// The shape of one particle pool: what its buffers hold and so how large
/// they are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(crate) struct PoolLayout {
    /// Particle slots.
    pub capacity: u32,
    /// Whether the pool records trail history.
    pub trail: bool,
    /// Whether the pool's alive list is sorted for drawing.
    pub sorted: bool,
}

impl PoolLayout {
    /// The particle slots' bytes.
    pub(crate) fn particle_bytes(&self) -> u64 {
        u64::from(self.capacity.max(1)) * PARTICLE_STRIDE
    }

    /// `dead_indices`: the two header words, then one free slot per particle.
    pub(crate) fn dead_bytes(&self) -> u64 {
        (u64::from(self.capacity.max(1)) + DEAD_LIST_BASE) * 4
    }

    /// `alive_indices`: one live slot per particle.
    pub(crate) fn alive_bytes(&self) -> u64 {
        u64::from(self.capacity.max(1)) * 4
    }

    /// Trail history, [`TRAIL_SAMPLES`] per slot; one placeholder sample
    /// when the pool records none.
    pub(crate) fn trail_bytes(&self) -> u64 {
        if self.trail {
            u64::from(self.capacity.max(1)) * TRAIL_SAMPLES as u64 * TRAIL_SAMPLE_SIZE
        } else {
            TRAIL_SAMPLE_SIZE
        }
    }

    /// The draw-order sort's entries: one key word and the slot per
    /// particle, the capacity rounded up to a power of two.
    pub(crate) fn sort_layout(&self) -> KeyedSortLayout {
        KeyedSortLayout::new(self.capacity, 1)
    }

    /// Sort keys, one per [`sort_layout`](Self::sort_layout) entry; none
    /// when the pool draws unsorted.
    pub(crate) fn key_bytes(&self) -> u64 {
        if self.sorted { self.sort_layout().bytes() } else { 0 }
    }

    /// Every byte the pool's buffers occupy.
    pub(crate) fn bytes(&self) -> u64 {
        self.particle_bytes()
            + self.dead_bytes()
            + self.alive_bytes()
            + INDIRECT_ARGS_SIZE
            + self.trail_bytes()
            + self.key_bytes()
    }

    /// Bytes each particle slot adds (the capacity-independent ones left
    /// out), for sizing a reduced pool under the budget.
    ///
    /// A sorted pool's keys grow with the capacity rounded up to a power of
    /// two, which never reaches twice the capacity, so it counts two keys per
    /// slot: `bytes() - per_particle_bytes()` is then an upper bound on the
    /// fixed part at every capacity.
    pub(crate) fn per_particle_bytes(&self) -> u64 {
        let one = Self { capacity: 1, ..*self };
        let two = Self { capacity: 2, ..*self };
        let rounding = if self.sorted {
            self.sort_layout().entry_bytes()
        } else {
            0
        };
        two.bytes() - one.bytes() + rounding
    }
}

/// Storage-buffer usage shared by every pool buffer, so the pool key and the
/// allocation agree. `COPY_SRC` lets tests and the alive readback copy out.
fn storage_usage() -> acacia_rhi::BufferUsages {
    acacia_rhi::BufferUsages::STORAGE | acacia_rhi::BufferUsages::COPY_DST | acacia_rhi::BufferUsages::COPY_SRC
}

/// Usage of the indirect-args buffer: drawn from, written by the compact
/// kernel, copied out for the alive readback.
fn indirect_usage() -> acacia_rhi::BufferUsages {
    acacia_rhi::BufferUsages::INDIRECT | storage_usage()
}

/// One particle pool's device buffers.
///
/// Recycled buffers may hold a previous owner's particles, so a pool is
/// always cleared (the compact kernel's `cs_clear`) before its first step.
pub(crate) struct ParticlePool {
    pub layout: PoolLayout,
    /// The particle slots, updated in place by every kernel.
    pub particles: Arc<acacia_gpu::api::Buffer>,
    /// Dead-slot stack (GPU-simulated pools only).
    pub dead: Option<Arc<acacia_gpu::api::Buffer>>,
    /// The live slots, in draw order once sorted.
    pub alive: Arc<acacia_gpu::api::Buffer>,
    /// `DrawIndexedIndirect` args; `instance_count` is the live count.
    pub indirect: Arc<acacia_gpu::api::Buffer>,
    /// Trail history (one placeholder sample without trails).
    pub trails: Arc<acacia_gpu::api::Buffer>,
    /// Sort keys, when sorted.
    pub keys: Option<Arc<acacia_gpu::api::Buffer>>,
}

impl ParticlePool {
    /// Allocate (or recycle from `pool`) a pool shaped like `layout`.
    pub(crate) fn acquire(gpu: &GpuDevice, pool: &mut BufferPool, layout: PoolLayout) -> Result<Self, GpuError> {
        Self::acquire_with(gpu, pool, layout, true)
    }

    /// Allocate (or recycle from `pool`) a draw-only pool for CPU-simulated
    /// particles (no dead-slot stack).
    pub(crate) fn acquire_draw(gpu: &GpuDevice, pool: &mut BufferPool, layout: PoolLayout) -> Result<Self, GpuError> {
        Self::acquire_with(gpu, pool, layout, false)
    }

    fn acquire_with(
        gpu: &GpuDevice,
        pool: &mut BufferPool,
        layout: PoolLayout,
        with_dead: bool,
    ) -> Result<Self, GpuError> {
        let usage = storage_usage();
        let dead = if with_dead {
            Some(pool.acquire(gpu, layout.dead_bytes(), usage, "acacia.particles.gpu.dead_indices")?)
        } else {
            None
        };
        let keys = if layout.sorted {
            Some(pool.acquire(gpu, layout.key_bytes(), usage, "acacia.particles.gpu.sort_keys")?)
        } else {
            None
        };
        Ok(Self {
            layout,
            particles: pool.acquire(gpu, layout.particle_bytes(), usage, "acacia.particles.gpu.particles")?,
            dead,
            alive: pool.acquire(gpu, layout.alive_bytes(), usage, "acacia.particles.gpu.alive_indices")?,
            indirect: pool.acquire(
                gpu,
                INDIRECT_ARGS_SIZE,
                indirect_usage(),
                "acacia.particles.gpu.indirect_args",
            )?,
            trails: pool.acquire(gpu, layout.trail_bytes(), usage, "acacia.particles.gpu.trails")?,
            keys,
        })
    }

    /// Park every buffer in `pool`'s warm list for reuse.
    pub(crate) fn release(self, pool: &mut BufferPool) {
        let layout = self.layout;
        let usage = storage_usage();
        pool.release(layout.particle_bytes(), usage, self.particles);
        if let Some(dead) = self.dead {
            pool.release(layout.dead_bytes(), usage, dead);
        }
        pool.release(layout.alive_bytes(), usage, self.alive);
        pool.release(INDIRECT_ARGS_SIZE, indirect_usage(), self.indirect);
        pool.release(layout.trail_bytes(), usage, self.trails);
        if let Some(keys) = self.keys {
            pool.release(layout.key_bytes(), usage, keys);
        }
    }
}

// ---------------------------------------------------------------------------
// Buffer pool (warm / cool)
// ---------------------------------------------------------------------------

/// Pool key: buffers are only interchangeable when both size and usage match.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct PoolKey {
    /// Buffer size in bytes.
    pub size: u64,
    /// `acacia_rhi::BufferUsages` bits.
    pub usage: u32,
}

impl PoolKey {
    /// Build a key from a size and usage flags.
    pub(crate) fn new(size: u64, usage: acacia_rhi::BufferUsages) -> Self {
        Self {
            size,
            usage: usage.bits(),
        }
    }
}

/// A warm buffer waiting for reuse, tagged with how many frames it has been idle.
struct PooledBuffer {
    buffer: Arc<acacia_gpu::api::Buffer>,
    idle_frames: u32,
}

/// Warm/cool buffer pool keyed by `(size, usage)`.
///
/// `acquire` reuses a warm buffer with a matching key when one exists (the
/// *same* handle, no reallocation), else allocates. `release` parks a buffer
/// in the warm list. [`tick_idle`](Self::tick_idle) ages warm buffers and
/// drops those idle for longer than `cool_after` frames.
pub(crate) struct BufferPool {
    warm: HashMap<PoolKey, Vec<PooledBuffer>>,
    cool_after: u32,
    /// Running total of bytes currently parked in the warm pool.
    warm_bytes: u64,
}

impl Default for BufferPool {
    fn default() -> Self {
        Self::new(DEFAULT_COOL_AFTER_FRAMES)
    }
}

/// Default number of idle frames before a warm buffer is dropped from the pool.
pub(crate) const DEFAULT_COOL_AFTER_FRAMES: u32 = 60;

impl BufferPool {
    /// Create a pool that drops buffers idle for more than `cool_after` frames.
    pub(crate) fn new(cool_after: u32) -> Self {
        Self {
            warm: HashMap::new(),
            cool_after,
            warm_bytes: 0,
        }
    }

    /// Total bytes currently parked in the warm pool (reclaimable).
    pub(crate) fn warm_bytes(&self) -> u64 {
        self.warm_bytes
    }

    /// Number of warm buffers parked for a given key.
    #[cfg(test)]
    pub(crate) fn warm_len(&self, key: &PoolKey) -> usize {
        self.warm.get(key).map(Vec::len).unwrap_or(0)
    }

    /// Acquire a buffer for `(size, usage)`, reusing a warm one if available.
    pub(crate) fn acquire(
        &mut self,
        gpu: &GpuDevice,
        size: u64,
        usage: acacia_rhi::BufferUsages,
        label: &str,
    ) -> Result<Arc<acacia_gpu::api::Buffer>, GpuError> {
        let key = PoolKey::new(size, usage);
        if let Some(pooled) = self.warm.get_mut(&key).and_then(Vec::pop) {
            self.warm_bytes = self.warm_bytes.saturating_sub(size);
            return Ok(pooled.buffer);
        }
        Ok(Arc::new(gpu.create_buffer(&acacia_rhi::BufferDescriptor::labeled(
            label, size, usage,
        ))?))
    }

    /// Return a buffer to the warm pool, keyed by `(size, usage)`.
    pub(crate) fn release(&mut self, size: u64, usage: acacia_rhi::BufferUsages, buffer: Arc<acacia_gpu::api::Buffer>) {
        let key = PoolKey::new(size, usage);
        self.warm
            .entry(key)
            .or_default()
            .push(PooledBuffer { buffer, idle_frames: 0 });
        self.warm_bytes = self.warm_bytes.saturating_add(size);
    }

    /// Advance all warm buffers by one frame and drop those idle past
    /// `cool_after`. Returns the number of bytes reclaimed.
    pub(crate) fn tick_idle(&mut self) -> u64 {
        let cool_after = self.cool_after;
        let mut reclaimed = 0u64;
        self.warm.retain(|key, list| {
            list.retain_mut(|p| {
                p.idle_frames += 1;
                if p.idle_frames > cool_after {
                    reclaimed += key.size;
                    false
                } else {
                    true
                }
            });
            !list.is_empty()
        });
        self.warm_bytes = self.warm_bytes.saturating_sub(reclaimed);
        reclaimed
    }

    /// Drop every warm buffer, returning the bytes reclaimed (the budget's
    /// first remedy).
    pub(crate) fn drain_warm(&mut self) -> u64 {
        let freed = self.warm_bytes;
        self.warm.clear();
        self.warm_bytes = 0;
        freed
    }
}

#[cfg(test)]
#[path = "../tests/gpu/buffers/mod.rs"]
mod tests;
