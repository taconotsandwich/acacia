use acacia_rhi::GraphicsFeatures;

use super::*;
use crate::vulkan::live_device::live_adapter;

#[test]
fn pooled_sizes_are_powers_of_two_between_the_floor_and_the_cap() {
    assert_eq!(pooled_size(1), MIN_POOLED_SIZE);
    assert_eq!(pooled_size(MIN_POOLED_SIZE), MIN_POOLED_SIZE);
    assert_eq!(pooled_size(MIN_POOLED_SIZE + 1), 2 * MIN_POOLED_SIZE);
    assert_eq!(pooled_size(MAX_POOLED_SIZE), MAX_POOLED_SIZE);
    assert_eq!(pooled_size(MAX_POOLED_SIZE + 1), MAX_POOLED_SIZE + 1);
}

#[test]
fn packed_writes_start_on_copy_alignment_and_skip_empty_ones() {
    assert_eq!(packed_size([]).unwrap(), 0);
    assert_eq!(packed_size([0, 0]).unwrap(), 0);
    assert_eq!(packed_size([5, 0, 3]).unwrap(), 12);
    assert_eq!(packed_size([4, 8]).unwrap(), 12);
    assert!(packed_size([usize::MAX, usize::MAX]).is_err());
}

#[test]
fn live_staging_memory_stays_mapped() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let staging = StagingBuffer::new(Arc::clone(&device.owner), 512).unwrap();
    assert!(!staging.allocation().info().mapped_data.is_null());
}

#[test]
fn live_packed_writes_land_at_aligned_offsets_in_one_buffer() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let pool = StagingPool::default();
    let mut writes = PackedWrites::reserve(&pool, &device.owner, [5, 0, 3]).unwrap();
    let (first, first_offset) = writes.push(&[1; 5]).unwrap();
    let (second, second_offset) = writes.push(&[2; 3]).unwrap();
    assert_eq!(first, second);
    assert_eq!((first_offset, second_offset), (0, 8));
    let staging = writes.into_staging().unwrap();
    // SAFETY: the staging buffer has never been submitted.
    let mapped = unsafe { staging.allocation().map() }.unwrap();
    assert_eq!(mapped.read(0, 5).unwrap(), [1; 5]);
    assert_eq!(mapped.read(8, 3).unwrap(), [2; 3]);
    drop(mapped);

    let none = PackedWrites::reserve(&pool, &device.owner, [0]).unwrap();
    assert!(none.into_staging().is_none());
}

#[test]
fn live_pool_reuses_the_smallest_buffer_that_fits() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let pool = StagingPool::default();
    let sizes = [1 << 10, 100 << 10, 300 << 10];
    let buffers: Vec<_> = sizes
        .iter()
        .map(|size| pool.acquire(&device.owner, *size).unwrap())
        .collect();
    let allocated: Vec<_> = buffers.iter().map(|buffer| buffer.size).collect();
    assert_eq!(allocated, [64 << 10, 128 << 10, 512 << 10]);
    pool.recycle(buffers);
    let before = device.owner.transfers.snapshot();
    let reused = pool.acquire(&device.owner, 70 << 10).unwrap();
    assert_eq!(reused.size, 128 << 10);
    let larger = pool.acquire(&device.owner, 600 << 10).unwrap();
    assert_eq!(larger.size, 1 << 20);
    assert_eq!(
        device
            .owner
            .transfers
            .snapshot()
            .since(before)
            .staging_allocations,
        1
    );
    assert!(pool.acquire(&device.owner, 0).is_err());
}

#[test]
fn live_pool_keeps_at_most_its_cap_and_no_oversized_buffers() {
    let Some(device) = live_adapter().and_then(|live| live.open(GraphicsFeatures::empty())) else {
        return;
    };
    let pool = StagingPool::default();
    let oversized = pool.acquire(&device.owner, MAX_POOLED_SIZE + 1).unwrap();
    assert_eq!(oversized.size, MAX_POOLED_SIZE + 1);
    pool.recycle(vec![oversized]);
    assert!(lock(&pool.buffers).is_empty());

    let buffers: Vec<_> = (0..MAX_POOLED_BUFFERS + 1)
        .map(|_| pool.acquire(&device.owner, 1).unwrap())
        .collect();
    pool.recycle(buffers);
    assert_eq!(lock(&pool.buffers).len(), MAX_POOLED_BUFFERS);
    assert_eq!(
        device.owner.memory_statistics().unwrap().allocations,
        MAX_POOLED_BUFFERS as u32
    );
    drop(pool);
    assert_eq!(device.owner.memory_statistics().unwrap().allocations, 0);
}
