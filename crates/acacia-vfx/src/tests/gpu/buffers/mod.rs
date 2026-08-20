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

#[test]
fn pool_reuse_returns_same_handle_no_realloc() {
    // Requires a GPU to allocate the buffer; skipped headlessly. This is the
    // Core pool invariant: release a buffer, acquire the same (size, usage)
    // -> the same Acacia buffer comes back (no reallocation).
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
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
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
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
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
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
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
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
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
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
