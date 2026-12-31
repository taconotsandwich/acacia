use std::ops::Range;

use acacia_rhi::{BufferReadback, BufferUsages, SubmissionId};

use super::GpuDevice;
use crate::api::Buffer;
use crate::error::GpuError;
use crate::readback::BufferCopy;

impl GpuDevice {
    pub(crate) fn check_submission_submitted(&self, required: SubmissionId) -> Result<(), GpuError> {
        let latest = *self.latest_submission.lock().unwrap();
        if latest.is_none_or(|latest| latest.value() < required.value()) {
            return Err(GpuError::Command(format!(
                "buffer readback dependency {} has not been submitted",
                required.value()
            )));
        }
        Ok(())
    }

    pub async fn read_buffer(
        &self,
        buffer: &Buffer,
        range: Range<u64>,
        after: Option<SubmissionId>,
    ) -> Result<Vec<u8>, GpuError> {
        if range.start > range.end || range.end > buffer.size() {
            return Err(GpuError::Command(format!(
                "buffer readback range {:?} exceeds the {}-byte buffer",
                range,
                buffer.size()
            )));
        }
        if range.is_empty() {
            return Ok(Vec::new());
        }
        if buffer.usage().contains(BufferUsages::MAP_READ) {
            let mut bytes = Vec::new();
            self.map_buffer(buffer, range, after, |mapped| bytes.extend_from_slice(mapped))
                .await?;
            return Ok(bytes);
        }
        BufferCopy::submit_range(self, buffer, range, after)?.read(self).await
    }

    /// Calls `visit` once with the bytes of `range` in a MAP_READ `buffer`, mapped in place
    /// after submission `after`, or the latest one, has completed. `visit` must not use this
    /// device.
    pub async fn map_buffer(
        &self,
        buffer: &Buffer,
        range: Range<u64>,
        after: Option<SubmissionId>,
        visit: impl FnOnce(&[u8]),
    ) -> Result<(), GpuError> {
        if range.start > range.end || range.end > buffer.size() {
            return Err(GpuError::Command(format!(
                "buffer mapping range {:?} exceeds the {}-byte buffer",
                range,
                buffer.size()
            )));
        }
        if !buffer.usage().contains(BufferUsages::MAP_READ) {
            return Err(GpuError::Command(
                "buffer mapping needs a buffer with MAP_READ usage".to_string(),
            ));
        }
        if range.is_empty() {
            visit(&[]);
            return Ok(());
        }
        let required = after
            .or(*self.latest_submission.lock().unwrap())
            .ok_or_else(|| GpuError::Command("mapped buffer readback requires submitted GPU work".to_string()))?;
        let mut visit = Some(visit);
        let visit_once = move |mapped: &[u8]| {
            if let Some(visit) = visit.take() {
                visit(mapped);
            }
        };
        let result = self
            .raw
            .map_buffer(
                BufferReadback {
                    buffer: buffer.raw(),
                    range,
                    after: required,
                },
                Box::new(visit_once),
            )
            .await;
        self.checked(result)
    }
}
