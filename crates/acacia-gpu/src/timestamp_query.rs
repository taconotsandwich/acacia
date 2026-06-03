use crate::device::GpuDevice;

/// Wraps wgpu timestamp query infrastructure for GPU profiling.
///
/// Each "slot" represents a begin/end timestamp pair, so internal query
/// capacity is `2 * capacity`. The typical per-frame flow is:
///
/// 1. Call `write_timestamp(encoder, slot * 2)` before a pass.
/// 2. Call `write_timestamp(encoder, slot * 2 + 1)` after a pass.
/// 3. Call `resolve(encoder)` once at end of frame.
/// 4. After GPU submission completes, call `map_readback()` to get results.
pub struct TimestampQueryPool {
    query_set: wgpu::QuerySet,
    resolve_buffer: wgpu::Buffer,
    readback_buffer: wgpu::Buffer,
    /// Number of timestamp *pairs* (the query set has `2 * capacity` entries).
    capacity: u32,
}

impl TimestampQueryPool {
    /// Create a new timestamp query pool.
    ///
    /// `capacity` is the number of timestamp *pairs*. The underlying
    /// `QuerySet` will have `2 * capacity` entries.
    ///
    /// Returns `None` unless the device has both `TIMESTAMP_QUERY` (for the query
    /// set and `resolve_query_set`) and `TIMESTAMP_QUERY_INSIDE_ENCODERS` (since
    /// this pool writes timestamps directly on the command encoder between passes).
    pub fn new(gpu: &GpuDevice, capacity: u32) -> Option<Self> {
        if !gpu.features().contains(
            wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS,
        ) {
            return None;
        }

        let query_count = capacity * 2;
        let query_set = gpu.device().create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("timestamp_query_pool"),
            ty: wgpu::QueryType::Timestamp,
            count: query_count,
        });

        // Each timestamp is a u64 (8 bytes).
        let buffer_size = (query_count as u64) * std::mem::size_of::<u64>() as u64;

        let resolve_buffer = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("timestamp_resolve"),
            size: buffer_size,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });

        let readback_buffer = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("timestamp_readback"),
            size: buffer_size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Some(Self {
            query_set,
            resolve_buffer,
            readback_buffer,
            capacity,
        })
    }

    /// Number of timestamp pairs this pool supports.
    pub fn capacity(&self) -> u32 {
        self.capacity
    }

    /// Write a single timestamp at the given query `index`.
    ///
    /// For a pass at slot `s`, write index `s * 2` before the pass and
    /// `s * 2 + 1` after the pass.
    pub fn write_timestamp(&self, encoder: &mut wgpu::CommandEncoder, index: u32) {
        let max = self.capacity * 2;
        if index >= max {
            return;
        }
        encoder.write_timestamp(&self.query_set, index);
    }

    /// Resolve all queries into the resolve buffer, then copy to the
    /// readback buffer for CPU access.
    ///
    /// `query_count` is the number of individual timestamps written this
    /// frame (not pairs). Pass `0` to resolve everything up to full capacity.
    pub fn resolve(&self, encoder: &mut wgpu::CommandEncoder, query_count: u32) {
        let count = if query_count == 0 {
            self.capacity * 2
        } else {
            query_count.min(self.capacity * 2)
        };
        if count == 0 {
            return;
        }
        let byte_size = (count as u64) * std::mem::size_of::<u64>() as u64;
        encoder.resolve_query_set(&self.query_set, 0..count, &self.resolve_buffer, 0);
        encoder.copy_buffer_to_buffer(&self.resolve_buffer, 0, &self.readback_buffer, 0, byte_size);
    }

    /// Map the readback buffer synchronously and return the raw timestamp
    /// values.
    ///
    /// This blocks until the GPU finishes. Returns an empty `Vec` on any
    /// mapping failure.
    pub fn map_readback(&self, gpu: &GpuDevice) -> Vec<u64> {
        let slice = self.readback_buffer.slice(..);

        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        gpu.device()
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("device poll");

        let Ok(Ok(())) = rx.recv() else {
            return Vec::new();
        };

        let data = slice.get_mapped_range();
        let timestamps: Vec<u64> = data
            .chunks_exact(8)
            .map(|chunk| u64::from_le_bytes(chunk.try_into().unwrap_or_default()))
            .collect();
        drop(data);
        self.readback_buffer.unmap();

        timestamps
    }

    /// The period in nanoseconds of one timestamp tick for the given adapter.
    ///
    /// Multiply `(end - begin) * period_ns / 1000.0` to get microseconds.
    pub fn timestamp_period_ns(gpu: &GpuDevice) -> f32 {
        gpu.queue().get_timestamp_period()
    }
}
