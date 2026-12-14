use acacia_gpu::{BufferStore, GpuBufferId};
use acacia_rhi::BufferUsages;

use crate::mesh_pool::{MeshPool, SpanAllocator, can_pool_source, next_pool_capacity, pool_growth_required};

#[test]
fn span_allocator_allocates_coalesces_and_trims() {
    let mut alloc = SpanAllocator::new();
    assert_eq!(alloc.alloc(0), Some(0));
    assert_eq!(alloc.used_len(), 0);

    let a = alloc.alloc(10).unwrap();
    let b = alloc.alloc(20).unwrap();
    let c = alloc.alloc(15).unwrap();
    assert_eq!((a, b, c), (0, 10, 30));
    assert_eq!(alloc.used_len(), 45);

    alloc.free(b, 20);
    alloc.free(a, 10);
    assert_eq!(alloc.free_span_count(), 1);
    assert_eq!(alloc.used_len(), 45);

    let d = alloc.alloc(25).unwrap();
    assert_eq!(d, 0);
    assert_eq!(alloc.free_span_count(), 1);

    let e = alloc.alloc(5).unwrap();
    assert_eq!(e, 25);
    assert_eq!(alloc.free_span_count(), 0);

    alloc.free(c, 15);
    assert_eq!(alloc.used_len(), 30);
    assert_eq!(alloc.free_span_count(), 0);

    alloc.free(0, 0);
    assert_eq!(alloc.used_len(), 30);
}

#[test]
fn span_allocator_coalesces_between_both_neighbors() {
    let mut alloc = SpanAllocator::new();
    let a = alloc.alloc(4).unwrap();
    let b = alloc.alloc(6).unwrap();
    let c = alloc.alloc(8).unwrap();
    let d = alloc.alloc(4).unwrap();
    assert_eq!((a, b, c, d), (0, 4, 10, 18));

    alloc.free(a, 4);
    alloc.free(c, 8);
    assert_eq!(alloc.free_span_count(), 2);

    alloc.free(b, 6);
    assert_eq!(alloc.free_span_count(), 1);
    let big = alloc.alloc(18).unwrap();
    assert_eq!(big, 0);
    assert_eq!(alloc.free_span_count(), 0);
}

#[test]
fn span_allocator_checks_overflow() {
    let mut alloc = SpanAllocator::new();
    let first = alloc.alloc(u32::MAX - 4);
    assert_eq!(first, Some(0));
    assert_eq!(alloc.alloc(8), None);
}

#[test]
fn next_pool_capacity_doubles_from_min_and_handles_saturation() {
    assert_eq!(next_pool_capacity(4096, 1000, 4096), 4096);
    assert_eq!(next_pool_capacity(100, 100, 4096), 100);
    assert_eq!(next_pool_capacity(0, 100, 4096), 4096);
    assert_eq!(next_pool_capacity(4096, 5000, 4096), 8192);
    assert_eq!(next_pool_capacity(4096, 8192, 4096), 8192);
    assert_eq!(next_pool_capacity(4096, 20000, 4096), 32768);
    assert_eq!(next_pool_capacity(4096, u32::MAX, 4096), u32::MAX);
}

#[test]
fn pool_helpers_validate_source_and_growth_conditions() {
    assert!(can_pool_source(
        BufferUsages::VERTEX.union(BufferUsages::COPY_SRC),
        64,
        64
    ));
    assert!(!can_pool_source(BufferUsages::VERTEX, 64, 64));
    assert!(!can_pool_source(
        BufferUsages::VERTEX.union(BufferUsages::COPY_SRC),
        63,
        64
    ));

    assert!(!pool_growth_required(10, 10, false, true));
    assert!(pool_growth_required(11, 10, false, true));
    assert!(pool_growth_required(0, 0, true, false));
    assert!(!pool_growth_required(0, 0, false, false));
    assert!(!pool_growth_required(10, 10, true, true));
}

#[test]
fn mesh_pool_rejects_missing_handles_without_gpu() {
    let mut pool = MeshPool::new();
    let buffers = BufferStore::new();
    assert_eq!(pool.ensure_vertices(GpuBufferId::PLACEHOLDER, 3, &buffers), None);
    assert_eq!(pool.ensure_indices(GpuBufferId::PLACEHOLDER, 3, &buffers), None);
    assert_eq!(pool.vertex_buffer(), None);
    assert_eq!(pool.index_buffer(), None);
    assert_eq!(pool.vertex_capacity(), 0);
    assert_eq!(pool.index_capacity(), 0);
    assert_eq!(pool.vertex_entry_count(), 0);
    assert_eq!(pool.index_entry_count(), 0);
    pool.evict_stale(&buffers);
    assert_eq!(pool.vertex_entry_count(), 0);
}

#[test]
fn ensure_vertices_accepts_copy_src_and_rejects_missing_copy_src() {
    use acacia_rhi::BufferDescriptor;

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut buffers = BufferStore::new();
    let stride = acacia_mesh::SURFACE_VERTEX_STRIDE;
    let src_valid = buffers.create(
        &gpu,
        &BufferDescriptor::labeled("valid_vb", stride, BufferUsages::VERTEX | BufferUsages::COPY_SRC),
    );
    let src_no_copy = buffers.create(
        &gpu,
        &BufferDescriptor::labeled("no_copy_vb", stride, BufferUsages::VERTEX),
    );

    let mut pool = MeshPool::new();
    assert_eq!(pool.ensure_vertices(src_valid, 1, &buffers), Some(0));
    assert_eq!(pool.ensure_vertices(src_no_copy, 1, &buffers), None);
}
