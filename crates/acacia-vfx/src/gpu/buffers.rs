//! GPU particle storage: the packed per-particle struct, per-emitter buffer
//! set (one in-place particle buffer + bookkeeping buffers), a warm/cool buffer
//! pool, and the budget-enforcement decision logic.
//!
//! The buffer *handles* are real [`acacia_gpu::api::Buffer`]s, so the pool's reuse and the
//! per-emitter allocation are only exercised end-to-end with a GPU. The pieces
//! that matter for CI — buffer sizing math, pool key reuse, and the budget
//! degradation order — are factored into pure functions / `Arc`-handle identity
//! so they unit-test without a device.

use std::collections::HashMap;
use std::sync::Arc;

use acacia_gpu::{GpuDevice, GpuError};
use bytemuck::{Pod, Zeroable};

/// Packed (AoS) GPU particle. Must match `struct Particle` in
/// `shaders/vfx/particle_common.wgsl` byte-for-byte (64 bytes, 16-aligned).
///
/// An AoS packed layout is used (rather than SoA) so each particle buffer is a
/// single storage binding — simpler bind groups and one buffer per emitter. The
/// fields mirror the CPU [`ParticleBuffer`](crate::buffer::ParticleBuffer)
/// (position/velocity/age/lifetime required; color/size/rotation optional).
// `align(16)` matches the WGSL `array<Particle>` element alignment (its max
// member alignment is the `vec4<f32>` color). The plain field offsets already
// match std430 (position@0, age@12, velocity@16, lifetime@28, color@32, ...);
// forcing 16-byte struct alignment makes the array stride identical too.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct ParticleGpu {
    /// World-space position.
    pub position: [f32; 3],
    /// Seconds since spawn.
    pub age: f32,
    /// World-space velocity.
    pub velocity: [f32; 3],
    /// Total lifetime in seconds.
    pub lifetime: f32,
    /// Linear RGBA color.
    pub color: [f32; 4],
    /// World-space (uniform) quad size.
    pub size: f32,
    /// Screen-space roll in radians.
    pub rotation: f32,
    /// Per-particle RNG stream seed.
    pub seed: u32,
    /// Bit 0 (`PARTICLE_ALIVE`) set while the slot holds a live particle.
    pub flags: u32,
}

/// Stride of one [`ParticleGpu`] in bytes.
pub const PARTICLE_STRIDE: u64 = std::mem::size_of::<ParticleGpu>() as u64;

const _: () = assert!(
    PARTICLE_STRIDE == 64,
    "ParticleGpu must be 64 bytes to match the WGSL Particle struct"
);
const _: () = assert!(
    std::mem::align_of::<ParticleGpu>() == 16,
    "ParticleGpu must be 16-byte aligned (vec4 color)"
);

/// `flags` bit marking a slot as a live particle (matches the WGSL constant).
pub const PARTICLE_ALIVE: u32 = 1;

/// Size of the `indirect_args` (DrawIndexedIndirect) buffer: 5 × u32 = 20 bytes.
///
/// The `instance_count` field (index 1) doubles as the atomic alive counter the
/// compact kernel increments, so there is no separate `alive_count` buffer (that
/// keeps the compact pass within the downlevel 4-storage-buffer limit).
pub const INDIRECT_ARGS_SIZE: u64 = 20;

/// Byte size of a particle buffer holding `max_particles` slots.
#[inline]
pub fn particle_buffer_size(max_particles: u32) -> u64 {
    u64::from(max_particles) * PARTICLE_STRIDE
}

/// Byte size of the `dead_indices` free-list buffer for `max_particles` slots.
///
/// Element `[0]` is the atomic free-slot count; elements `[1..=max_particles]`
/// hold free slot indices. So the buffer needs `(max_particles + 1)` u32s.
#[inline]
pub fn dead_indices_size(max_particles: u32) -> u64 {
    (u64::from(max_particles) + 1) * 4
}

/// Byte size of the compacted `alive_indices` list for `max_particles` slots.
#[inline]
pub fn alive_indices_size(max_particles: u32) -> u64 {
    u64::from(max_particles) * 4
}

/// Initial contents of the `dead_indices` free list for a fresh emitter: every
/// slot is free.
///
/// Matches the spawn/compact stack protocol exactly — `[0]` is the free-slot
/// count and `[1..=capacity]` are the free slot indices. A full list is
/// `[capacity, 0, 1, ..., capacity-1]` (`capacity + 1` u32s): count =
/// `capacity`, with the stack holding every slot id once. spawn pops from the
/// top (`atomicSub` returns the old count `prev`, reading `dead_indices[prev]`),
/// so the pop order is slot `capacity-1`, `capacity-2`, ..., `0` — every slot is
/// handed out exactly once before the list empties.
///
/// Pure (no device) so the seeding convention is unit-testable.
pub fn free_list_seed_contents(capacity: u32) -> Vec<u32> {
    let cap = capacity.max(1);
    let mut data = Vec::with_capacity(cap as usize + 1);
    data.push(cap); // [0] = free-slot count (all slots free)
    data.extend(0..cap); // [1..=cap] = slot indices 0..cap-1
    data
}

/// Upload the full free-list seed (see [`free_list_seed_contents`]) into a
/// `dead_indices` buffer so a fresh emitter can spawn on frame 1 (W3).
///
/// COMPILE-VERIFIED ONLY (needs a queue); the seed *contents* are unit-tested
/// via [`free_list_seed_contents`].
pub fn seed_free_list(
    gpu: &GpuDevice,
    dead_indices: &acacia_gpu::api::Buffer,
    capacity: u32,
) -> Result<(), GpuError> {
    let seed = free_list_seed_contents(capacity);
    gpu.write_buffer(dead_indices, 0, bytemuck::cast_slice(&seed))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Per-emitter buffer set
// ---------------------------------------------------------------------------

/// Storage-buffer usage flags shared by every particle storage buffer. Pulled
/// out so the pool key (`size`, `usage`) and the actual allocation agree.
pub fn particle_storage_usage() -> acacia_gpu::api::BufferUsages {
    acacia_gpu::api::BufferUsages::STORAGE
        | acacia_gpu::api::BufferUsages::COPY_DST
        | acacia_gpu::api::BufferUsages::COPY_SRC
}

/// Usage flags for the indirect-args buffer (read by `draw_indexed_indirect`).
///
/// `COPY_SRC` is included so the GPU-written `instance_count` (the alive count)
/// can be copied to a staging buffer for readback — used by the multi-frame GPU
/// test to verify the free-list lifecycle, and harmless for the draw path.
pub fn indirect_args_usage() -> acacia_gpu::api::BufferUsages {
    acacia_gpu::api::BufferUsages::INDIRECT
        | acacia_gpu::api::BufferUsages::STORAGE
        | acacia_gpu::api::BufferUsages::COPY_DST
        | acacia_gpu::api::BufferUsages::COPY_SRC
}

/// The full set of GPU buffers backing one GPU-simulated emitter.
///
/// One particle buffer, updated in place by the spawn/simulate/compact kernels,
/// plus the bookkeeping buffers from the spec table (dead_indices,
/// alive_indices, indirect_args). Buffers are persistent across frames; only
/// `SimParams` is re-uploaded each frame. The alive count lives in
/// `indirect_args.instance_count` (no separate buffer) so the compact pass stays
/// within the 4-storage-buffer downlevel limit.
///
/// COMPILE-VERIFIED ONLY: allocation requires a [`acacia_gpu::api::Device`]; the dispatch
/// that consumes these buffers cannot run without a GPU.
pub struct ParticleGpuBuffers {
    /// The particle slots, read and written in place by every kernel.
    pub particles: Arc<acacia_gpu::api::Buffer>,
    /// Free-list of dead slots for the spawn pass to reclaim.
    pub dead_indices: Arc<acacia_gpu::api::Buffer>,
    /// Compacted alive-slot index list (instance N -> alive_indices[N]).
    pub alive_indices: Arc<acacia_gpu::api::Buffer>,
    /// `DrawIndexedIndirect` args (20 bytes); `instance_count` (field 1) is the
    /// atomic alive counter written by compact.
    pub indirect_args: Arc<acacia_gpu::api::Buffer>,
    /// Slot capacity these buffers were sized for (== emitter max_particles).
    pub capacity: u32,
    /// The emitter's clear generation these buffers last matched. When the
    /// emitter is cleared (stop, restart, clear) its generation moves on and the
    /// orchestrator [`reset`](Self::reset)s the buffers before the next use.
    pub clear_generation: u32,
}

/// Indirect args with no live instances: six quad indices, zero instances.
const EMPTY_INDIRECT_ARGS: [u32; 5] = [6, 0, 0, 0, 0];

impl ParticleGpuBuffers {
    /// Allocate a fresh buffer set for `capacity` particles from `pool`.
    ///
    /// Every slot starts dead and the `dead_indices` free list is **seeded
    /// full** (see [`reset`](Self::reset)), so frame 1's spawn already has all
    /// `capacity` slots available (W3): without this seed a fresh — or
    /// pool-recycled, hence possibly stale — buffer set would report zero free
    /// slots, or replay a previous owner's particles.
    ///
    /// COMPILE-VERIFIED ONLY (needs a device + queue).
    pub fn acquire(
        gpu: &GpuDevice,
        pool: &mut BufferPool,
        capacity: u32,
    ) -> Result<Self, GpuError> {
        let cap = capacity.max(1);
        let usage = particle_storage_usage();
        let buffers = Self {
            particles: pool.acquire(
                gpu,
                particle_buffer_size(cap),
                usage,
                "acacia.particles.gpu.particles",
            )?,
            dead_indices: pool.acquire(
                gpu,
                dead_indices_size(cap),
                usage,
                "acacia.particles.gpu.dead_indices",
            )?,
            alive_indices: pool.acquire(
                gpu,
                alive_indices_size(cap),
                usage,
                "acacia.particles.gpu.alive_indices",
            )?,
            indirect_args: pool.acquire(
                gpu,
                INDIRECT_ARGS_SIZE,
                indirect_args_usage(),
                "acacia.particles.gpu.indirect_args",
            )?,
            capacity: cap,
            clear_generation: 0,
        };
        buffers.reset(gpu)?;
        Ok(buffers)
    }

    /// Kill every particle: zero the particle slots (every `flags` clear =
    /// dead), seed the free list full, and zero the drawn instance count so a
    /// paused emitter that is cleared also stops drawing at once.
    ///
    /// COMPILE-VERIFIED ONLY (needs a queue).
    pub fn reset(&self, gpu: &GpuDevice) -> Result<(), GpuError> {
        let zeros = vec![0u8; particle_buffer_size(self.capacity) as usize];
        gpu.write_buffer(&self.particles, 0, &zeros)?;
        seed_free_list(gpu, &self.dead_indices, self.capacity)?;
        gpu.write_buffer(
            &self.indirect_args,
            0,
            bytemuck::cast_slice(&EMPTY_INDIRECT_ARGS),
        )?;
        Ok(())
    }

    /// Return every owned buffer to `pool`'s warm pool for reuse.
    ///
    /// Called when an emitter stops, leaves the GPU backend, or is despawned.
    /// Existing particles are dropped (per spec). COMPILE-VERIFIED ONLY.
    pub fn release(self, pool: &mut BufferPool) {
        let cap = self.capacity;
        let usage = particle_storage_usage();
        pool.release(particle_buffer_size(cap), usage, self.particles);
        pool.release(dead_indices_size(cap), usage, self.dead_indices);
        pool.release(alive_indices_size(cap), usage, self.alive_indices);
        pool.release(
            INDIRECT_ARGS_SIZE,
            indirect_args_usage(),
            self.indirect_args,
        );
    }

    /// Total GPU bytes this emitter's buffers occupy (for budget accounting).
    pub fn byte_size(&self) -> u64 {
        super::budget::emitter_byte_size(self.capacity)
    }
}

// ---------------------------------------------------------------------------
// Buffer pool (warm / cool)
// ---------------------------------------------------------------------------

/// Pool key: buffers are only interchangeable when both size and usage match.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PoolKey {
    /// Buffer size in bytes.
    pub size: u64,
    /// `acacia_gpu::api::BufferUsages` bits.
    pub usage: u32,
}

impl PoolKey {
    /// Build a key from a size and usage flags.
    pub fn new(size: u64, usage: acacia_gpu::api::BufferUsages) -> Self {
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

/// Warm/cool buffer pool keyed by `(size, usage)` (spec §10 "Buffer Pools").
///
/// `acquire` reuses a warm buffer with a matching key when one exists (returning
/// the *same* underlying handle — no realloc), else allocates. `release` returns
/// a buffer to the warm list. [`tick_idle`](Self::tick_idle) ages warm buffers;
/// once a buffer has been idle for [`cool_after`](Self::cool_after) frames it is
/// dropped (its GPU memory reclaimed).
///
/// The reuse path and aging are pure bookkeeping over `Arc<acacia_gpu::api::Buffer>`
/// handles and are unit-tested via handle identity (`Arc::ptr_eq`) using a
/// real device when one is available, and via the pure helpers otherwise.
pub struct BufferPool {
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
pub const DEFAULT_COOL_AFTER_FRAMES: u32 = 60;

impl BufferPool {
    /// Create a pool that drops buffers idle for more than `cool_after` frames.
    pub fn new(cool_after: u32) -> Self {
        Self {
            warm: HashMap::new(),
            cool_after,
            warm_bytes: 0,
        }
    }

    /// Idle-frame threshold after which warm buffers are reclaimed.
    pub fn cool_after(&self) -> u32 {
        self.cool_after
    }

    /// Total bytes currently parked in the warm pool (reclaimable).
    pub fn warm_bytes(&self) -> u64 {
        self.warm_bytes
    }

    /// Number of warm buffers parked for a given key.
    pub fn warm_len(&self, key: &PoolKey) -> usize {
        self.warm.get(key).map(Vec::len).unwrap_or(0)
    }

    /// Acquire a buffer for `(size, usage)`, reusing a warm one if available.
    ///
    /// Returns the *same* `Arc<acacia_gpu::api::Buffer>` handle that was last released for
    /// this key when one is warm (no realloc), else creates a new buffer.
    /// COMPILE-VERIFIED ONLY for the allocation path (needs a device).
    pub fn acquire(
        &mut self,
        gpu: &GpuDevice,
        size: u64,
        usage: acacia_gpu::api::BufferUsages,
        label: &str,
    ) -> Result<Arc<acacia_gpu::api::Buffer>, GpuError> {
        let key = PoolKey::new(size, usage);
        if let Some(list) = self.warm.get_mut(&key) {
            if let Some(pooled) = list.pop() {
                self.warm_bytes = self.warm_bytes.saturating_sub(size);
                return Ok(pooled.buffer);
            }
        }
        Ok(Arc::new(gpu.create_buffer(
            &acacia_gpu::api::BufferDescriptor {
                label: Some(label),
                size,
                usage,
            },
        )?))
    }

    /// Return a buffer to the warm pool, keyed by `(size, usage)`.
    pub fn release(
        &mut self,
        size: u64,
        usage: acacia_gpu::api::BufferUsages,
        buffer: Arc<acacia_gpu::api::Buffer>,
    ) {
        let key = PoolKey::new(size, usage);
        self.warm.entry(key).or_default().push(PooledBuffer {
            buffer,
            idle_frames: 0,
        });
        self.warm_bytes = self.warm_bytes.saturating_add(size);
    }

    /// Advance all warm buffers by one frame and drop those idle past
    /// [`cool_after`](Self::cool_after). Returns the number of bytes reclaimed.
    pub fn tick_idle(&mut self) -> u64 {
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

    /// Forcibly drop every warm buffer (e.g. under hard memory pressure),
    /// returning the bytes reclaimed. Used by the budget's first degradation
    /// step ("reclaim cool pool").
    pub fn drain_warm(&mut self) -> u64 {
        let freed = self.warm_bytes;
        self.warm.clear();
        self.warm_bytes = 0;
        freed
    }
}

#[cfg(test)]
#[path = "../tests/gpu/buffers/mod.rs"]
mod tests;
