use std::{collections::hash_map::Entry, sync::Arc};

use acacia_rhi::{PollMode, RhiError, RhiResult, TimestampReadback, TimestampResults};
use parking_lot::Mutex;

use crate::device::{NativeQuerySet, WgpuDevice};

pub(crate) struct PendingTimestampReadback {
    request: TimestampReadback,
    _query_set: NativeQuerySet,
    _resolve: wgpu::Buffer,
    staging: wgpu::Buffer,
    completion: Arc<Mutex<Option<Result<(), wgpu::BufferAsyncError>>>>,
}

impl Drop for PendingTimestampReadback {
    fn drop(&mut self) {
        let failed = self.completion.lock().as_ref().is_some_and(Result::is_err);
        if !failed {
            self.staging.unmap();
        }
    }
}

impl WgpuDevice {
    pub(crate) fn read_timestamps_impl(
        &self,
        request: &TimestampReadback,
    ) -> RhiResult<Option<TimestampResults>> {
        if let Err(error) = self.check_lost() {
            self.timestamp_readbacks.lock().clear();
            return Err(error);
        }
        let query_set = self.query_sets.lock().get_cloned(request.query_set)?;
        request.validate(
            &query_set.descriptor,
            self.submissions.lock().latest_submitted,
        )?;
        {
            let mut pending = self.timestamp_readbacks.lock();
            match pending.entry(request.query_set.to_bits()) {
                Entry::Vacant(entry) => {
                    entry.insert(self.schedule_timestamp_readback(request, query_set)?);
                    return Ok(None);
                }
                Entry::Occupied(entry) if entry.get().request != *request => {
                    return Err(RhiError::InvalidDescriptor {
                        object: "timestamp readback",
                        reason: "query set already has a different pending timestamp readback"
                            .into(),
                    });
                }
                Entry::Occupied(_) => {}
            }
        }
        // Drive map callbacks without waiting, including on repeated calls before completion.
        if let Err(error) = self.poll_impl(PollMode::Poll) {
            self.timestamp_readbacks
                .lock()
                .remove(&request.query_set.to_bits());
            return Err(error);
        }
        let mut pending = self.timestamp_readbacks.lock();
        let entry = pending.entry(request.query_set.to_bits());
        let Entry::Occupied(entry) = entry else {
            unreachable!("api_gate keeps the pending request alive through polling");
        };
        let completion = entry.get().completion.lock().clone();
        let Some(completion) = completion else {
            return Ok(None);
        };
        let readback = entry.remove();
        completion.map_err(|error| RhiError::Backend {
            backend: acacia_rhi::BackendId::WGPU,
            code: "timestamp_map".into(),
            message: error.to_string(),
        })?;
        let mapped = readback
            .staging
            .slice(..)
            .get_mapped_range()
            .map_err(|error| RhiError::Backend {
                backend: acacia_rhi::BackendId::WGPU,
                code: "timestamp_map".into(),
                message: error.to_string(),
            })?;
        let values = mapped
            .as_chunks::<8>()
            .0
            .iter()
            .map(|&bytes| u64::from_ne_bytes(bytes))
            .collect();
        drop(mapped);
        Ok(Some(TimestampResults {
            values,
            valid_bits: None,
        }))
    }

    fn schedule_timestamp_readback(
        &self,
        request: &TimestampReadback,
        query_set: NativeQuerySet,
    ) -> RhiResult<PendingTimestampReadback> {
        let size = u64::from(request.range.end - request.range.start) * 8;
        if size > self.device.limits().max_buffer_size {
            return Err(RhiError::ResourceExhausted {
                reason: "timestamp readback exceeds the native buffer size limit".into(),
            });
        }
        let resolve = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("timestamp resolve"),
            size,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("timestamp readback"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("timestamp readback"),
            });
        encoder.resolve_query_set(&query_set.value, request.range.clone(), &resolve, 0);
        encoder.copy_buffer_to_buffer(&resolve, 0, &staging, 0, size);
        // api_gate orders this copy after the validated RHI submission on the same queue.
        self.queue.submit([encoder.finish()]);
        let completion = Arc::new(Mutex::new(None));
        let callback_completion = Arc::clone(&completion);
        staging
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                *callback_completion.lock() = Some(result);
            });
        Ok(PendingTimestampReadback {
            request: request.clone(),
            _query_set: query_set,
            _resolve: resolve,
            staging,
            completion,
        })
    }
}

#[cfg(test)]
#[path = "tests/timestamps/mod.rs"]
mod tests;
