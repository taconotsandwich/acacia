use acacia_rhi::{SubmissionId, TimestampReadback, TimestampResults};

use crate::api::{CommandEncoder, QuerySet, QuerySetDescriptor, QueryType};
use crate::{GpuDevice, GpuError, GraphicsFeatures};

/// Timestamp storage for one in-flight profiling frame. The caller must retain
/// this pool and consume its results before recording another frame into it.
pub struct TimestampQueryPool {
    query_set: QuerySet,
    capacity: u32,
}

impl TimestampQueryPool {
    pub fn new(gpu: &GpuDevice, capacity: u32) -> Option<Self> {
        let required =
            GraphicsFeatures::TIMESTAMP_QUERY | GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS;
        if capacity == 0 || !gpu.features().contains(required) {
            return None;
        }
        Self::timestamp_period_ns(gpu)?;
        let query_set = gpu
            .create_query_set(&QuerySetDescriptor {
                label: Some("timestamp query pool"),
                ty: QueryType::Timestamp,
                count: capacity.checked_mul(2)?,
            })
            .ok()?;
        Some(Self {
            query_set,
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

    /// Poll completed results without waiting for this or any later submission.
    pub fn read_completed(
        &self,
        gpu: &GpuDevice,
        query_count: u32,
        after: SubmissionId,
    ) -> Result<Option<TimestampResults>, GpuError> {
        if query_count == 0 || query_count > self.capacity * 2 {
            return Err(GpuError::Command("invalid timestamp result count".into()));
        }
        gpu.checked(gpu.raw_device().read_timestamps(&TimestampReadback {
            query_set: self.query_set.raw(),
            range: 0..query_count,
            after,
        }))
    }

    #[must_use]
    pub fn timestamp_period_ns(gpu: &GpuDevice) -> Option<f32> {
        gpu.capabilities()
            .timestamp_period_picoseconds
            .value()
            .copied()
            .filter(|period| *period > 0)
            .map(|picoseconds| picoseconds as f32 / 1_000.0)
    }
}

#[cfg(test)]
#[path = "tests/timestamp_query/mod.rs"]
mod tests;
