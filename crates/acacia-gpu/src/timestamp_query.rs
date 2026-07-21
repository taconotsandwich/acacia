use crate::api::{
    Buffer, BufferDescriptor, CommandEncoder, QuerySet, QuerySetDescriptor, QueryType,
};
use crate::device::GpuDevice;
use crate::{BufferUsages, GraphicsFeatures};

pub struct TimestampQueryPool {
    query_set: QuerySet,
    resolve_buffer: Buffer,
    readback_buffer: Buffer,
    capacity: u32,
}

impl TimestampQueryPool {
    pub fn new(gpu: &GpuDevice, capacity: u32) -> Option<Self> {
        let required =
            GraphicsFeatures::TIMESTAMP_QUERY | GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS;
        if capacity == 0 || !gpu.features().contains(required) {
            return None;
        }
        let query_count = capacity.checked_mul(2)?;
        let buffer_size = u64::from(query_count) * std::mem::size_of::<u64>() as u64;
        let query_set = gpu
            .create_query_set(&QuerySetDescriptor {
                label: Some("timestamp query pool"),
                ty: QueryType::Timestamp,
                count: query_count,
            })
            .ok()?;
        let resolve_buffer = gpu
            .create_buffer(&BufferDescriptor {
                label: Some("timestamp resolve"),
                size: buffer_size,
                usage: BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            })
            .ok()?;
        let readback_buffer = gpu
            .create_buffer(&BufferDescriptor {
                label: Some("timestamp readback"),
                size: buffer_size,
                usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
            .ok()?;
        Some(Self {
            query_set,
            resolve_buffer,
            readback_buffer,
            capacity,
        })
    }

    #[must_use]
    pub fn capacity(&self) -> u32 {
        self.capacity
    }

    pub fn write_timestamp(&self, encoder: &mut CommandEncoder, index: u32) {
        if index < self.capacity * 2 {
            encoder.write_timestamp(&self.query_set, index);
        }
    }

    pub fn resolve(&self, encoder: &mut CommandEncoder, query_count: u32) {
        let count = if query_count == 0 {
            self.capacity * 2
        } else {
            query_count.min(self.capacity * 2)
        };
        if count == 0 {
            return;
        }
        let bytes = u64::from(count) * std::mem::size_of::<u64>() as u64;
        encoder.resolve_query_set(&self.query_set, 0..count, &self.resolve_buffer, 0);
        encoder.copy_buffer_to_buffer(&self.resolve_buffer, 0, &self.readback_buffer, 0, bytes);
    }

    pub fn map_readback(&self, gpu: &GpuDevice) -> Vec<u64> {
        let bytes = pollster::block_on(gpu.read_buffer(
            &self.readback_buffer,
            0..self.readback_buffer.size(),
            None,
        ));
        let Ok(bytes) = bytes else {
            return Vec::new();
        };
        bytes
            .chunks_exact(8)
            .map(|chunk| u64::from_le_bytes(chunk.try_into().unwrap_or_default()))
            .collect()
    }

    #[must_use]
    pub fn timestamp_period_ns(gpu: &GpuDevice) -> f32 {
        gpu.capabilities()
            .timestamp_period_picoseconds
            .value()
            .copied()
            .map(|picoseconds| picoseconds as f32 / 1_000.0)
            .unwrap_or(1.0)
    }
}
