//! GPU particle storage: the packed per-particle struct, per-emitter buffer
//! set (ping-pong + bookkeeping buffers), a warm/cool buffer pool, and the
//! budget-enforcement decision logic.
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
/// single storage binding — simpler bind groups and one ping-pong copy. The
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
/// Two particle buffers (`buffer_a`/`buffer_b`) form the ping-pong pair, plus
/// the bookkeeping buffers from the spec table (dead_indices, alive_indices,
/// indirect_args). Buffers are persistent across frames; only `SimParams` is
/// re-uploaded each frame. The alive count lives in `indirect_args.instance_count`
/// (no separate buffer) so the compact pass stays within the 4-storage-buffer
/// downlevel limit.
///
/// COMPILE-VERIFIED ONLY: allocation requires a [`acacia_gpu::api::Device`]; the dispatch
/// that consumes these buffers cannot run without a GPU.
pub struct ParticleGpuBuffers {
    /// Ping particle buffer (read source for simulate).
    pub buffer_a: Arc<acacia_gpu::api::Buffer>,
    /// Pong particle buffer (write target for simulate).
    pub buffer_b: Arc<acacia_gpu::api::Buffer>,
    /// Free-list of dead slots for the spawn pass to reclaim.
    pub dead_indices: Arc<acacia_gpu::api::Buffer>,
    /// Compacted alive-slot index list (instance N -> alive_indices[N]).
    pub alive_indices: Arc<acacia_gpu::api::Buffer>,
    /// `DrawIndexedIndirect` args (20 bytes); `instance_count` (field 1) is the
    /// atomic alive counter written by compact.
    pub indirect_args: Arc<acacia_gpu::api::Buffer>,
    /// Slot capacity these buffers were sized for (== emitter max_particles).
    pub capacity: u32,
    /// Which buffer is the current read source (`false` = A, `true` = B). The
    /// orchestrator flips this each simulated frame.
    pub read_is_b: bool,
}

impl ParticleGpuBuffers {
    /// Allocate a fresh buffer set for `capacity` particles from `pool`.
    ///
    /// The particle buffers start zero-initialized (every slot's `flags` clear =
    /// dead), and the `dead_indices` free list is **seeded full** via
    /// [`seed_free_list`] so frame 1's spawn already has all `capacity` slots
    /// available (W3): without this seed a fresh — or pool-recycled, hence
    /// possibly stale — `dead_indices` buffer would report zero free slots and a
    /// new emitter would spawn nothing until a compact happened to push slots.
    ///
    /// COMPILE-VERIFIED ONLY (needs a device + queue).
    pub fn acquire(
        gpu: &GpuDevice,
        pool: &mut BufferPool,
        capacity: u32,
    ) -> Result<Self, GpuError> {
        let cap = capacity.max(1);
        let pbytes = particle_buffer_size(cap);
        let usage = particle_storage_usage();
        let dead_indices = pool.acquire(
            gpu,
            dead_indices_size(cap),
            usage,
            "acacia.particles.gpu.dead_indices",
        )?;
        // Seed the free list so spawn sees `cap` free slots on the very first
        // frame (and to scrub any stale contents of a pool-recycled buffer).
        seed_free_list(gpu, &dead_indices, cap)?;
        Ok(Self {
            buffer_a: pool.acquire(gpu, pbytes, usage, "acacia.particles.gpu.particles_a")?,
            buffer_b: pool.acquire(gpu, pbytes, usage, "acacia.particles.gpu.particles_b")?,
            dead_indices,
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
            read_is_b: false,
        })
    }

    /// Return every owned buffer to `pool`'s warm pool for reuse.
    ///
    /// Called when an emitter flips GPU->CPU or is despawned. Existing particles
    /// are dropped (per spec). COMPILE-VERIFIED ONLY.
    pub fn release(self, pool: &mut BufferPool) {
        let cap = self.capacity;
        let usage = particle_storage_usage();
        let pbytes = particle_buffer_size(cap);
        pool.release(pbytes, usage, self.buffer_a);
        pool.release(pbytes, usage, self.buffer_b);
        pool.release(dead_indices_size(cap), usage, self.dead_indices);
        pool.release(alive_indices_size(cap), usage, self.alive_indices);
        pool.release(
            INDIRECT_ARGS_SIZE,
            indirect_args_usage(),
            self.indirect_args,
        );
    }

    /// `(read, write)` particle buffers for this frame's simulate pass, honoring
    /// the ping-pong flag.
    pub fn read_write(&self) -> (&Arc<acacia_gpu::api::Buffer>, &Arc<acacia_gpu::api::Buffer>) {
        if self.read_is_b {
            (&self.buffer_b, &self.buffer_a)
        } else {
            (&self.buffer_a, &self.buffer_b)
        }
    }

    /// Flip the ping-pong: the buffer written this frame becomes next frame's
    /// read source.
    pub fn swap(&mut self) {
        self.read_is_b = !self.read_is_b;
    }

    /// Total GPU bytes this emitter's buffers occupy (for budget accounting).
    pub fn byte_size(&self) -> u64 {
        let cap = self.capacity;
        particle_buffer_size(cap) * 2
            + dead_indices_size(cap)
            + alive_indices_size(cap)
            + INDIRECT_ARGS_SIZE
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
                mapped_at_creation: false,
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
mod tests {
    use super::*;

    #[test]
    fn particle_stride_is_64() {
        assert_eq!(PARTICLE_STRIDE, 64);
        assert_eq!(std::mem::size_of::<ParticleGpu>(), 64);
    }

    #[test]
    fn buffer_sizes_match_capacity() {
        assert_eq!(particle_buffer_size(0), 0);
        assert_eq!(particle_buffer_size(10), 640);
        // dead_indices needs an extra header u32.
        assert_eq!(dead_indices_size(0), 4);
        assert_eq!(dead_indices_size(10), 44);
        assert_eq!(alive_indices_size(10), 40);
        assert_eq!(INDIRECT_ARGS_SIZE, 20);
    }

    #[test]
    fn free_list_seed_is_full_and_matches_stack_protocol() {
        // A full free list: [count, slot0, slot1, ...] = [cap, 0, 1, ..., cap-1].
        let seed = free_list_seed_contents(5);
        assert_eq!(seed, vec![5, 0, 1, 2, 3, 4]);
        // Header counts every slot; one u32 header + `cap` slot ids fills exactly
        // the dead_indices buffer (`dead_indices_size` u32s).
        assert_eq!(seed[0] as usize, 5);
        assert_eq!(seed.len() as u64 * 4, dead_indices_size(5));
        // Slot ids are exactly 0..cap, each once (no duplicates / no OOB).
        let mut ids = seed[1..].to_vec();
        ids.sort_unstable();
        assert_eq!(ids, (0..5).collect::<Vec<_>>());
        // Capacity is clamped to >= 1 (mirrors `acquire`).
        assert_eq!(free_list_seed_contents(0), vec![1, 0]);
    }

    /// Try to bring up a real GPU device; `None` in headless CI (no hardware).
    /// Mirrors `acacia_gpu`'s own `try_init_gpu` test gate (`GpuDevice::new`
    /// rejects software renderers, so it errors when there is no real GPU).
    fn try_gpu() -> Option<acacia_gpu::GpuDevice> {
        acacia_gpu::GpuDevice::new(None).ok()
    }

    #[test]
    fn pool_reuse_returns_same_handle_no_realloc() {
        // Requires a GPU to allocate the buffer; skipped headlessly. This is the
        // Core pool invariant: release a buffer, acquire the same (size, usage)
        // -> the same Acacia buffer comes back (no reallocation).
        let Some(gpu) = try_gpu() else {
            return;
        };
        let mut pool = BufferPool::default();
        let usage = particle_storage_usage();

        let first = pool.acquire(&gpu, 256, usage, "test").unwrap();
        let first_ptr = Arc::as_ptr(&first);
        assert_eq!(pool.warm_len(&PoolKey::new(256, usage)), 0);

        pool.release(256, usage, first);
        assert_eq!(pool.warm_len(&PoolKey::new(256, usage)), 1);
        assert_eq!(pool.warm_bytes(), 256);

        let second = pool.acquire(&gpu, 256, usage, "test").unwrap();
        // Same handle reused: no realloc.
        assert!(
            std::ptr::eq(Arc::as_ptr(&second), first_ptr),
            "acquire after release must return the same buffer handle"
        );
        // Reuse drained the warm pool.
        assert_eq!(pool.warm_len(&PoolKey::new(256, usage)), 0);
        assert_eq!(pool.warm_bytes(), 0);
    }

    #[test]
    fn pool_distinct_keys_do_not_alias() {
        let Some(gpu) = try_gpu() else {
            return;
        };
        let mut pool = BufferPool::default();
        let usage = particle_storage_usage();

        let a = pool.acquire(&gpu, 256, usage, "a").unwrap();
        pool.release(256, usage, a);
        // A different size must NOT reuse the 256-byte warm buffer.
        let b = pool.acquire(&gpu, 512, usage, "b").unwrap();
        let b_ptr = Arc::as_ptr(&b);
        // The 256 buffer is still warm; the 512 one was freshly allocated.
        assert_eq!(pool.warm_len(&PoolKey::new(256, usage)), 1);
        pool.release(512, usage, b);
        let b2 = pool.acquire(&gpu, 512, usage, "b").unwrap();
        assert!(std::ptr::eq(Arc::as_ptr(&b2), b_ptr));
    }

    #[test]
    fn pool_cool_reclaim_after_idle_frames() {
        let Some(gpu) = try_gpu() else {
            return;
        };
        // Cool after 2 idle frames.
        let mut pool = BufferPool::new(2);
        let usage = particle_storage_usage();
        let buf = pool.acquire(&gpu, 128, usage, "cool").unwrap();
        pool.release(128, usage, buf);
        assert_eq!(pool.warm_bytes(), 128);

        // Frames 1 and 2: still warm (idle_frames <= cool_after).
        assert_eq!(pool.tick_idle(), 0);
        assert_eq!(pool.tick_idle(), 0);
        assert_eq!(pool.warm_bytes(), 128);
        // Frame 3: idle_frames (3) > cool_after (2) -> reclaimed.
        assert_eq!(pool.tick_idle(), 128);
        assert_eq!(pool.warm_bytes(), 0);
    }

    #[test]
    fn buffer_set_byte_size_matches_components() {
        let Some(gpu) = try_gpu() else {
            return;
        };
        let mut pool = BufferPool::default();
        let buffers = ParticleGpuBuffers::acquire(&gpu, &mut pool, 100).unwrap();
        // 2 particle buffers + dead_indices + alive_indices + indirect_args
        // (the alive count lives in indirect_args.instance_count, no separate
        // buffer).
        let expected = particle_buffer_size(100) * 2
            + dead_indices_size(100)
            + alive_indices_size(100)
            + INDIRECT_ARGS_SIZE;
        assert_eq!(buffers.byte_size(), expected);
        // Releasing returns every buffer to the warm pool.
        buffers.release(&mut pool);
        assert_eq!(pool.warm_bytes(), expected);
    }

    #[test]
    fn ping_pong_swaps_read_write() {
        let Some(gpu) = try_gpu() else {
            return;
        };
        let mut pool = BufferPool::default();
        let mut buffers = ParticleGpuBuffers::acquire(&gpu, &mut pool, 8).unwrap();
        let (r0, w0) = buffers.read_write();
        let (r0p, w0p) = (Arc::as_ptr(r0), Arc::as_ptr(w0));
        buffers.swap();
        let (r1, w1) = buffers.read_write();
        // After a swap, read/write are exchanged.
        assert!(std::ptr::eq(Arc::as_ptr(r1), w0p));
        assert!(std::ptr::eq(Arc::as_ptr(w1), r0p));
    }

    #[test]
    fn pool_key_distinguishes_size_and_usage() {
        let a = PoolKey::new(64, acacia_gpu::api::BufferUsages::STORAGE);
        let b = PoolKey::new(128, acacia_gpu::api::BufferUsages::STORAGE);
        let c = PoolKey::new(64, acacia_gpu::api::BufferUsages::INDIRECT);
        assert_ne!(a, b);
        assert_ne!(a, c);
        assert_eq!(a, PoolKey::new(64, acacia_gpu::api::BufferUsages::STORAGE));
    }
}
