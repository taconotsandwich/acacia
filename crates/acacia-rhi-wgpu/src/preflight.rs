use acacia_rhi::{BufferUsages, FrameOperation, OrderedSubmission, RhiError, RhiResult};

use crate::device::{NativeBuffer, WgpuDevice};

impl WgpuDevice {
    /// Runs the pass rules core does not own yet.
    ///
    /// Transfer commands are fully validated by `OrderedSubmission::validate`,
    /// so this walk skips them rather than checking anything twice.
    pub(crate) fn preflight_submission(&self, submission: &OrderedSubmission) -> RhiResult<()> {
        for command_packet in &submission.packets {
            for operation in &command_packet.operations {
                match operation {
                    FrameOperation::Transfer(_) => {}
                    FrameOperation::Compute(packet) => self.preflight_compute(packet)?,
                    FrameOperation::Render(packet) => self.preflight_render(packet)?,
                }
            }
        }
        Ok(())
    }

    pub(crate) fn check_timestamp_writes(
        &self,
        writes: acacia_rhi::TimestampWrites,
    ) -> RhiResult<()> {
        if !self
            .info
            .capabilities
            .features
            .contains(acacia_rhi::GraphicsFeatures::TIMESTAMP_QUERY)
        {
            return Err(RhiError::RequiredFeatureMissing {
                feature: "TIMESTAMP_QUERY",
            });
        }
        let query = self.query_sets.lock().get_cloned(writes.query_set)?;
        if query.descriptor.ty != acacia_rhi::QueryType::Timestamp {
            return Err(invalid("pass timestamps require a timestamp query set"));
        }
        for index in [writes.beginning_of_pass, writes.end_of_pass]
            .into_iter()
            .flatten()
        {
            if index >= query.descriptor.count {
                return Err(invalid("timestamp query index is out of bounds"));
            }
        }
        if writes.beginning_of_pass.is_some() && writes.beginning_of_pass == writes.end_of_pass {
            return Err(invalid(
                "beginning and end pass timestamps must use different queries",
            ));
        }
        Ok(())
    }

    pub(crate) fn check_slice(
        &self,
        slice: acacia_rhi::BufferSlice,
        usage: BufferUsages,
    ) -> RhiResult<()> {
        self.check_buffer_not_mapped(slice.buffer)?;
        let buffer = self.buffers.lock().get_cloned(slice.buffer)?;
        require_usage(buffer.descriptor.usage, usage, "buffer slice")?;
        let size = slice
            .size
            .unwrap_or(buffer.descriptor.size.saturating_sub(slice.offset));
        validate_range(buffer.descriptor.size, slice.offset, size, "buffer slice")
    }

    pub(crate) fn check_buffer_range(
        &self,
        handle: acacia_rhi::BufferHandle,
        offset: u64,
        size: u64,
        usage: BufferUsages,
    ) -> RhiResult<NativeBuffer> {
        self.check_buffer_not_mapped(handle)?;
        let buffer = self.buffers.lock().get_cloned(handle)?;
        require_usage(buffer.descriptor.usage, usage, "buffer operation")?;
        validate_range(buffer.descriptor.size, offset, size, "buffer operation")?;
        Ok(buffer)
    }

    pub(crate) fn check_buffer_not_mapped(
        &self,
        handle: acacia_rhi::BufferHandle,
    ) -> RhiResult<()> {
        if self.active_readbacks.lock().contains(&handle.to_bits()) {
            return Err(RhiError::InvalidDescriptor {
                object: "compiled frame",
                reason: "submission references a buffer with an active readback".into(),
            });
        }
        Ok(())
    }
}

fn validate_range(total: u64, offset: u64, size: u64, operation: &'static str) -> RhiResult<()> {
    if size == 0 || offset.checked_add(size).is_none_or(|end| end > total) {
        Err(invalid(format!(
            "{operation} range is empty, overflowing, or out of bounds"
        )))
    } else {
        Ok(())
    }
}

pub(crate) fn require_usage<T>(actual: T, required: T, operation: &'static str) -> RhiResult<()>
where
    T: Copy + std::ops::BitAnd<Output = T> + PartialEq,
{
    if actual & required == required {
        Ok(())
    } else {
        Err(RhiError::UsageMismatch {
            reason: format!("{operation} lacks its required usage"),
        })
    }
}

pub(crate) fn invalid(reason: impl Into<String>) -> RhiError {
    RhiError::InvalidDescriptor {
        object: "compiled frame",
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::validate_range;

    #[test]
    fn packet_ranges_reject_empty_and_overflowing_regions() {
        assert!(validate_range(16, 0, 0, "test").is_err());
        assert!(validate_range(16, u64::MAX, 4, "test").is_err());
        assert!(validate_range(16, 4, 12, "test").is_ok());
    }
}
