use std::ops::Range;

use acacia_rhi::{BufferReadback, SubmissionId};

use super::GpuDevice;
use crate::api::{Buffer, BufferDescriptor, BufferUsages, CommandEncoderDescriptor};
use crate::error::GpuError;

impl GpuDevice {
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
            self.map_buffer(buffer, range, after, |mapped| {
                bytes.extend_from_slice(mapped)
            })
            .await?;
            return Ok(bytes);
        }
        if !buffer.usage().contains(BufferUsages::COPY_SRC) {
            return Err(GpuError::Command(
                "buffer readback source lacks COPY_SRC usage or a MAP_READ submission dependency"
                    .to_string(),
            ));
        }
        if !range.start.is_multiple_of(4) {
            return Err(GpuError::Command(
                "buffer readback offset must be four-byte aligned".to_string(),
            ));
        }
        if let Some(required) = after {
            let latest = *self.latest_submission.lock().unwrap();
            if latest.is_none_or(|latest| latest.get() < required.get()) {
                return Err(GpuError::Command(format!(
                    "buffer readback dependency {} has not been submitted",
                    required.get()
                )));
            }
        }

        let requested_size = range.end - range.start;
        let copy_size = requested_size
            .checked_add(3)
            .map(|size| size & !3)
            .ok_or_else(|| GpuError::Command("buffer readback size overflows".to_string()))?;
        let copy_end = range
            .start
            .checked_add(copy_size)
            .ok_or_else(|| GpuError::Command("buffer readback range overflows".to_string()))?;
        if copy_end > buffer.size() {
            return Err(GpuError::Command(
                "unaligned buffer tail cannot be copied for readback".to_string(),
            ));
        }
        let staging = self.create_buffer(&BufferDescriptor {
            label: Some("buffer readback staging"),
            size: copy_size,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        })?;
        let mut encoder = self.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("buffer readback copy"),
        });
        encoder.copy_buffer_to_buffer(buffer, range.start, &staging, 0, copy_size);
        let copy_submission = self.submit(encoder.finish())?;
        let result = self
            .raw
            .read_buffer(BufferReadback {
                buffer: staging.raw(),
                range: 0..copy_size,
                after: copy_submission,
            })
            .await;
        let mut data = self.checked(result)?;
        data.truncate(
            usize::try_from(requested_size)
                .map_err(|_| GpuError::Command("buffer readback size exceeds usize".to_string()))?,
        );
        Ok(data)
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
            .ok_or_else(|| {
                GpuError::Command("mapped buffer readback requires submitted GPU work".to_string())
            })?;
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
