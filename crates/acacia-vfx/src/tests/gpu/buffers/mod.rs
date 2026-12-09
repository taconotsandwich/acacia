use super::*;
use crate::gpu::program::GpuParticle;

fn layout(capacity: u32, trail: bool, sorted: bool) -> PoolLayout {
    PoolLayout {
        capacity,
        trail,
        sorted,
    }
}

#[test]
fn a_device_particle_is_96_bytes() {
    assert_eq!(PARTICLE_STRIDE, 96);
    assert_eq!(std::mem::size_of::<GpuParticle>(), 96);
}

#[test]
fn pool_buffers_scale_with_capacity() {
    let plain = layout(10, false, false);
    assert_eq!(plain.particle_bytes(), 960);
    // The dead list carries two header words: the free count and the
    // particles spawned so far.
    assert_eq!(plain.dead_bytes(), (10 + 2) * 4);
    assert_eq!(plain.alive_bytes(), 40);
    assert_eq!(INDIRECT_ARGS_SIZE, 20);
    // No trail history: one placeholder sample. No sort: no keys.
    assert_eq!(plain.trail_bytes(), 16);
    assert_eq!(plain.key_bytes(), 0);
    assert_eq!(plain.bytes(), 960 + 48 + 40 + 20 + 16);
}

#[test]
fn an_empty_layout_still_holds_one_slot() {
    let empty = layout(0, false, false);
    assert_eq!(empty.particle_bytes(), PARTICLE_STRIDE);
    assert_eq!(empty.alive_bytes(), 4);
    assert_eq!(empty.sort_layout().count(), 1);
}

#[test]
fn trails_and_sorting_add_their_buffers() {
    let trail = layout(10, true, false);
    assert_eq!(trail.trail_bytes(), 10 * TRAIL_SAMPLES as u64 * 16);
    // The sort runs over the capacity rounded up to a power of two.
    let sorted = layout(10, false, true);
    assert_eq!(sorted.sort_layout().count(), 16);
    assert_eq!(sorted.key_bytes(), 16 * 8);
    assert!(sorted.bytes() > layout(10, false, false).bytes());
}

#[test]
fn per_particle_bytes_is_the_cost_of_one_more_slot() {
    for base in [layout(0, false, false), layout(0, true, false)] {
        let per = base.per_particle_bytes();
        let at = |capacity| PoolLayout { capacity, ..base }.bytes();
        assert_eq!(at(3) - at(2), per, "{base:?}");
        assert!(per >= PARTICLE_STRIDE);
    }
}

#[test]
fn per_particle_bytes_is_the_same_for_a_pool_of_any_capacity() {
    // The per-slot cost belongs to the pool's shape; the capacity of the
    // layout it is asked on does not change it.
    for (trail, sorted) in [(false, false), (true, false), (false, true), (true, true)] {
        let per = layout(1, trail, sorted).per_particle_bytes();
        for capacity in [0, 2, 3, 10, 600] {
            assert_eq!(
                layout(capacity, trail, sorted).per_particle_bytes(),
                per,
                "capacity {capacity}, trail {trail}, sorted {sorted}"
            );
        }
    }
}

#[test]
fn per_particle_bytes_bound_a_sorted_pool_at_every_capacity() {
    // The sort keys round the capacity up to a power of two, so the linear
    // cost the budget uses must never undercount.
    let base = layout(1, true, true);
    let per = base.per_particle_bytes();
    let fixed = base.bytes() - per;
    for capacity in 1..=600 {
        let actual = PoolLayout { capacity, ..base }.bytes();
        assert!(
            actual <= fixed + per * u64::from(capacity),
            "capacity {capacity}: {actual} bytes"
        );
    }
}

#[test]
fn pool_reuse_returns_same_handle_no_realloc() {
    // Release a buffer, acquire the same (size, usage): the same buffer
    // comes back. Needs a device to allocate; skipped headlessly.
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut pool = BufferPool::default();
    let usage = storage_usage();

    let first = pool.acquire(&gpu, 256, usage, "test").unwrap();
    let first_ptr = Arc::as_ptr(&first);
    assert_eq!(pool.warm_len(&PoolKey::new(256, usage)), 0);

    pool.release(256, usage, first);
    assert_eq!(pool.warm_len(&PoolKey::new(256, usage)), 1);
    assert_eq!(pool.warm_bytes(), 256);

    let second = pool.acquire(&gpu, 256, usage, "test").unwrap();
    assert!(
        std::ptr::eq(Arc::as_ptr(&second), first_ptr),
        "acquire after release must return the same buffer handle"
    );
    assert_eq!(pool.warm_len(&PoolKey::new(256, usage)), 0);
    assert_eq!(pool.warm_bytes(), 0);
}

#[test]
fn pool_distinct_keys_do_not_alias() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut pool = BufferPool::default();
    let usage = storage_usage();

    let a = pool.acquire(&gpu, 256, usage, "a").unwrap();
    pool.release(256, usage, a);
    // A different size must not reuse the 256-byte warm buffer.
    let b = pool.acquire(&gpu, 512, usage, "b").unwrap();
    let b_ptr = Arc::as_ptr(&b);
    assert_eq!(pool.warm_len(&PoolKey::new(256, usage)), 1);
    pool.release(512, usage, b);
    let b2 = pool.acquire(&gpu, 512, usage, "b").unwrap();
    assert!(std::ptr::eq(Arc::as_ptr(&b2), b_ptr));
}

#[test]
fn pool_cool_reclaim_after_idle_frames() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut pool = BufferPool::new(2);
    let usage = storage_usage();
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
fn a_released_particle_pool_parks_every_buffer() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut pool = BufferPool::default();
    let shape = layout(100, true, true);
    let particles = ParticlePool::acquire(&gpu, &mut pool, shape).unwrap();
    assert!(particles.keys.is_some());
    particles.release(&mut pool);
    assert_eq!(pool.warm_bytes(), shape.bytes());
    // The next pool of the same shape reuses all of them.
    let again = ParticlePool::acquire(&gpu, &mut pool, shape).unwrap();
    assert_eq!(pool.warm_bytes(), 0);
    again.release(&mut pool);
    assert_eq!(pool.drain_warm(), shape.bytes());
    assert_eq!(pool.warm_bytes(), 0);
}

#[test]
fn pool_key_distinguishes_size_and_usage() {
    let a = PoolKey::new(64, acacia_rhi::BufferUsages::STORAGE);
    let b = PoolKey::new(128, acacia_rhi::BufferUsages::STORAGE);
    let c = PoolKey::new(64, acacia_rhi::BufferUsages::INDIRECT);
    assert_ne!(a, b);
    assert_ne!(a, c);
    assert_eq!(a, PoolKey::new(64, acacia_rhi::BufferUsages::STORAGE));
}
