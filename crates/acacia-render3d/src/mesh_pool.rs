//! Persistent GPU vertex and index pool for batched 3D mesh rendering.

use std::collections::HashMap;

use acacia_ecs::Resource;
use acacia_gpu::api::CommandEncoderDescriptor;
use acacia_gpu::{BufferStore, GpuBufferId, GpuDevice};
use acacia_mesh::SURFACE_VERTEX_STRIDE;
use acacia_rhi::{BufferDescriptor, BufferUsages};

const INDEX_STRIDE: u64 = std::mem::size_of::<u32>() as u64;
const MIN_VERTEX_CAPACITY: u32 = 4096;
const MIN_INDEX_CAPACITY: u32 = 16384;

/// Contiguous free span inside a [`SpanAllocator`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FreeSpan {
    pub offset: u32,
    pub len: u32,
}

/// First-fit free-list allocator tracking sub-allocations in element units.
#[derive(Debug, Default)]
pub struct SpanAllocator {
    used_len: u32,
    free_spans: Vec<FreeSpan>,
}

impl SpanAllocator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn used_len(&self) -> u32 {
        self.used_len
    }

    pub fn free_span_count(&self) -> usize {
        self.free_spans.len()
    }

    /// Allocate `len` contiguous elements, reusing the earliest fitting free span.
    pub fn alloc(&mut self, len: u32) -> Option<u32> {
        if len == 0 {
            return Some(0);
        }
        if let Some((idx, span)) = self
            .free_spans
            .iter()
            .copied()
            .enumerate()
            .find(|(_, span)| span.len >= len)
        {
            if span.len == len {
                self.free_spans.remove(idx);
            } else {
                self.free_spans[idx] = FreeSpan {
                    offset: span.offset + len,
                    len: span.len - len,
                };
            }
            return Some(span.offset);
        }
        let offset = self.used_len;
        self.used_len = self.used_len.checked_add(len)?;
        Some(offset)
    }

    /// Free a previously allocated span, coalescing neighbours and trimming the tail.
    pub fn free(&mut self, offset: u32, len: u32) {
        if len == 0 {
            return;
        }
        let pos = self.free_spans.partition_point(|span| span.offset < offset);
        self.free_spans.insert(pos, FreeSpan { offset, len });

        if pos + 1 < self.free_spans.len() {
            let cur = self.free_spans[pos];
            let next = self.free_spans[pos + 1];
            if cur.offset + cur.len == next.offset {
                self.free_spans[pos].len += next.len;
                self.free_spans.remove(pos + 1);
            }
        }
        if pos > 0 {
            let prev = self.free_spans[pos - 1];
            let cur = self.free_spans[pos];
            if prev.offset + prev.len == cur.offset {
                self.free_spans[pos - 1].len += cur.len;
                self.free_spans.remove(pos);
            }
        }
        while let Some(last) = self.free_spans.last().copied() {
            if last.offset + last.len == self.used_len {
                self.free_spans.pop();
                self.used_len = last.offset;
            } else {
                break;
            }
        }
    }
}

/// Power-of-two pool growth target accommodating `required` elements.
pub fn next_pool_capacity(current: u32, required: u32, min_cap: u32) -> u32 {
    if required <= current {
        return current;
    }
    let mut cap = current.max(min_cap);
    while cap < required {
        match cap.checked_mul(2) {
            Some(next) => cap = next,
            None => return required,
        }
    }
    cap
}

/// Whether a source GPU buffer can be copied into the persistent pool.
pub fn can_pool_source(src_usage: BufferUsages, src_size: u64, required_bytes: u64) -> bool {
    src_usage.contains(BufferUsages::COPY_SRC) && src_size >= required_bytes
}

/// Whether a pool backing buffer must be allocated or grown before flushing copies.
pub fn pool_growth_required(used_len: u32, capacity: u32, has_pending: bool, has_buffer: bool) -> bool {
    used_len > capacity || (has_pending && !has_buffer)
}

#[derive(Clone, Copy, Debug)]
struct PoolEntry {
    offset: u32,
    len: u32,
    bytes: u64,
}

#[derive(Clone, Copy, Debug)]
struct PendingCopy {
    src: GpuBufferId,
    dst_offset_bytes: u64,
    bytes: u64,
}

fn evict_entries(alloc: &mut SpanAllocator, entries: &mut HashMap<GpuBufferId, PoolEntry>, buffers: &BufferStore) {
    entries.retain(|src, entry| {
        let live = buffers.get(*src).is_ok_and(|buf| buf.size() >= entry.bytes);
        if !live {
            alloc.free(entry.offset, entry.len);
        }
        live
    });
}

fn ensure_pool_span(
    alloc: &mut SpanAllocator,
    entries: &mut HashMap<GpuBufferId, PoolEntry>,
    pending: &mut Vec<PendingCopy>,
    src: GpuBufferId,
    count: u32,
    stride: u64,
    buffers: &BufferStore,
) -> Option<u32> {
    if let Some(entry) = entries.get(&src).copied() {
        if entry.len == count {
            return Some(entry.offset);
        }
        entries.remove(&src);
        alloc.free(entry.offset, entry.len);
    }
    let bytes = u64::from(count) * stride;
    let src_buf = buffers.get(src).ok()?;
    if !can_pool_source(src_buf.usage(), src_buf.size(), bytes) {
        return None;
    }
    let offset = alloc.alloc(count)?;
    entries.insert(
        src,
        PoolEntry {
            offset,
            len: count,
            bytes,
        },
    );
    if bytes > 0 {
        pending.push(PendingCopy {
            src,
            dst_offset_bytes: u64::from(offset) * stride,
            bytes,
        });
    }
    Some(offset)
}

/// Persistent pooled vertex and index buffers fed incrementally on the GPU.
///
/// Each source vertex or index buffer is copied once via
/// `copy_buffer_to_buffer` and reclaimed when its source [`GpuBufferId`] is
/// destroyed from [`BufferStore`].
#[derive(Default)]
pub struct MeshPool {
    vertex_buffer: Option<GpuBufferId>,
    vertex_capacity: u32,
    vertex_alloc: SpanAllocator,
    vertex_entries: HashMap<GpuBufferId, PoolEntry>,
    pending_vertex_copies: Vec<PendingCopy>,

    index_buffer: Option<GpuBufferId>,
    index_capacity: u32,
    index_alloc: SpanAllocator,
    index_entries: HashMap<GpuBufferId, PoolEntry>,
    pending_index_copies: Vec<PendingCopy>,
}

impl Resource for MeshPool {}

impl MeshPool {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn vertex_buffer(&self) -> Option<GpuBufferId> {
        self.vertex_buffer
    }

    pub fn index_buffer(&self) -> Option<GpuBufferId> {
        self.index_buffer
    }

    pub fn vertex_capacity(&self) -> u32 {
        self.vertex_capacity
    }

    pub fn index_capacity(&self) -> u32 {
        self.index_capacity
    }

    pub fn vertex_entry_count(&self) -> usize {
        self.vertex_entries.len()
    }

    pub fn index_entry_count(&self) -> usize {
        self.index_entries.len()
    }

    /// Reclaim pool spans whose source GPU buffers were destroyed.
    pub fn evict_stale(&mut self, buffers: &BufferStore) {
        evict_entries(&mut self.vertex_alloc, &mut self.vertex_entries, buffers);
        evict_entries(&mut self.index_alloc, &mut self.index_entries, buffers);
    }

    /// Ensure `src_vb` (`vertex_count` vertices) resides in the pool, returning its `base_vertex`.
    pub fn ensure_vertices(&mut self, src_vb: GpuBufferId, vertex_count: u32, buffers: &BufferStore) -> Option<u32> {
        ensure_pool_span(
            &mut self.vertex_alloc,
            &mut self.vertex_entries,
            &mut self.pending_vertex_copies,
            src_vb,
            vertex_count,
            SURFACE_VERTEX_STRIDE,
            buffers,
        )
    }

    /// Ensure `src_ib` (`index_count` u32 indices) resides in the pool, returning its `first_index`.
    pub fn ensure_indices(&mut self, src_ib: GpuBufferId, index_count: u32, buffers: &BufferStore) -> Option<u32> {
        ensure_pool_span(
            &mut self.index_alloc,
            &mut self.index_entries,
            &mut self.pending_index_copies,
            src_ib,
            index_count,
            INDEX_STRIDE,
            buffers,
        )
    }

    /// Grow pool backing buffers if needed and copy all newly staged meshes on the GPU.
    ///
    /// Returns `true` when GPU commands were submitted.
    pub fn flush(&mut self, gpu: &GpuDevice, buffers: &mut BufferStore) -> bool {
        let need_v_grow = pool_growth_required(
            self.vertex_alloc.used_len(),
            self.vertex_capacity,
            !self.pending_vertex_copies.is_empty(),
            self.vertex_buffer.is_some(),
        );
        let need_i_grow = pool_growth_required(
            self.index_alloc.used_len(),
            self.index_capacity,
            !self.pending_index_copies.is_empty(),
            self.index_buffer.is_some(),
        );

        if !need_v_grow && !need_i_grow && self.pending_vertex_copies.is_empty() && self.pending_index_copies.is_empty()
        {
            return false;
        }

        let old_v = if need_v_grow { self.vertex_buffer } else { None };
        let old_v_cap = self.vertex_capacity;
        let new_v = if need_v_grow {
            let new_cap = next_pool_capacity(self.vertex_capacity, self.vertex_alloc.used_len(), MIN_VERTEX_CAPACITY);
            let desc = BufferDescriptor::labeled(
                "mesh_pool_vertices",
                u64::from(new_cap) * SURFACE_VERTEX_STRIDE,
                BufferUsages::VERTEX
                    .union(BufferUsages::STORAGE)
                    .union(BufferUsages::COPY_DST)
                    .union(BufferUsages::COPY_SRC),
            );
            let id = buffers.create(gpu, &desc);
            self.vertex_buffer = Some(id);
            self.vertex_capacity = new_cap;
            Some(id)
        } else {
            None
        };

        let old_i = if need_i_grow { self.index_buffer } else { None };
        let old_i_cap = self.index_capacity;
        let new_i = if need_i_grow {
            let new_cap = next_pool_capacity(self.index_capacity, self.index_alloc.used_len(), MIN_INDEX_CAPACITY);
            let desc = BufferDescriptor::labeled(
                "mesh_pool_indices",
                u64::from(new_cap) * INDEX_STRIDE,
                BufferUsages::INDEX
                    .union(BufferUsages::COPY_DST)
                    .union(BufferUsages::COPY_SRC),
            );
            let id = buffers.create(gpu, &desc);
            self.index_buffer = Some(id);
            self.index_capacity = new_cap;
            Some(id)
        } else {
            None
        };

        let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("mesh_pool_upload"),
        });

        if let (Some(old_id), Some(new_id)) = (old_v, new_v)
            && old_v_cap > 0
            && let (Ok(src), Ok(dst)) = (buffers.get(old_id), buffers.get(new_id))
        {
            encoder.copy_buffer_to_buffer(src, 0, dst, 0, u64::from(old_v_cap) * SURFACE_VERTEX_STRIDE);
        }
        if let (Some(old_id), Some(new_id)) = (old_i, new_i)
            && old_i_cap > 0
            && let (Ok(src), Ok(dst)) = (buffers.get(old_id), buffers.get(new_id))
        {
            encoder.copy_buffer_to_buffer(src, 0, dst, 0, u64::from(old_i_cap) * INDEX_STRIDE);
        }

        if let Some(dst_v_id) = self.vertex_buffer
            && let Ok(dst_v) = buffers.get(dst_v_id)
        {
            for copy in self.pending_vertex_copies.drain(..) {
                if let Ok(src) = buffers.get(copy.src) {
                    encoder.copy_buffer_to_buffer(src, 0, dst_v, copy.dst_offset_bytes, copy.bytes);
                }
            }
        } else {
            self.pending_vertex_copies.clear();
        }

        if let Some(dst_i_id) = self.index_buffer
            && let Ok(dst_i) = buffers.get(dst_i_id)
        {
            for copy in self.pending_index_copies.drain(..) {
                if let Ok(src) = buffers.get(copy.src) {
                    encoder.copy_buffer_to_buffer(src, 0, dst_i, copy.dst_offset_bytes, copy.bytes);
                }
            }
        } else {
            self.pending_index_copies.clear();
        }

        let _ = gpu.submit(encoder.finish());

        if let Some(old_id) = old_v {
            let _ = buffers.release_handle(old_id);
        }
        if let Some(old_id) = old_i {
            let _ = buffers.release_handle(old_id);
        }

        true
    }
}

#[cfg(test)]
#[path = "tests/mesh_pool/mod.rs"]
mod tests;
