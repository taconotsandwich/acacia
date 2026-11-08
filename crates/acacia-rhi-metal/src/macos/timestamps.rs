use std::sync::Arc;

use acacia_rhi::{
    BackendId, FrameOperation, GraphicsFeatures, OrderedSubmission, PollMode, QuerySetDescriptor,
    RhiError, RhiResult, SubmissionId, TimestampReadback, TimestampResults, TransferCommand,
};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_foundation::{NSObjectProtocol, NSRange, NSString};
use objc2_metal::{
    MTLCommonCounterSetTimestamp, MTLCounterSampleBuffer, MTLCounterSampleBufferDescriptor,
    MTLCounterSamplingPoint, MTLCounterSet, MTLDevice, MTLResourceOptions, MTLStorageMode,
};
use parking_lot::Mutex;

use super::{
    device::MetalDevice,
    resources::{
        MetalBuffer, MetalCounterSampleBuffer, NativeQuerySet, NativeQueryStorage,
        NativeTimestampQueries,
    },
};

mod calibration;
mod encoding;
mod ordering;

pub(crate) use ordering::TimestampOrdering;

pub(crate) const TIMESTAMP_FEATURES: GraphicsFeatures =
    GraphicsFeatures::TIMESTAMP_QUERY.union(GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SamplingMode {
    Stage,
    Command,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TimestampRejection {
    MissingSamplingSelector,
    SamplingPointsUnavailable {
        stage: bool,
        draw: bool,
        dispatch: bool,
        blit: bool,
    },
    MissingCounterSetSelector,
    TimestampCounterSetUnavailable,
    MissingClockSelector,
    NonMonotonicClocks {
        sample: usize,
        cpu_went_backward: bool,
        gpu_went_backward: bool,
    },
    InsufficientCalibrationSpan {
        window: usize,
        cpu_span_ns: u64,
        gpu_span: u64,
    },
    UnrepresentableCalibrationPeriod {
        window: usize,
        cpu_span_ns: u64,
        gpu_span: u64,
    },
    UnstableCalibration {
        periods_picoseconds: [u64; 3],
        spread_ppm: u128,
        minimum_cpu_span_ns: u64,
        minimum_gpu_span: u64,
    },
    ScratchAllocationFailed,
}

pub(crate) struct TimestampSupport {
    counter_set: Retained<ProtocolObject<dyn MTLCounterSet>>,
    pub(crate) mode: SamplingMode,
    pub(crate) calibration: calibration::Calibration,
    scratch: Option<MetalBuffer>,
}

fn supported_mode(
    device: &ProtocolObject<dyn MTLDevice>,
) -> Result<SamplingMode, TimestampRejection> {
    if !device.respondsToSelector(objc2::sel!(supportsCounterSampling:)) {
        return Err(TimestampRejection::MissingSamplingSelector);
    }
    let stage = device.supportsCounterSampling(MTLCounterSamplingPoint::AtStageBoundary);
    let draw = device.supportsCounterSampling(MTLCounterSamplingPoint::AtDrawBoundary);
    let dispatch = device.supportsCounterSampling(MTLCounterSamplingPoint::AtDispatchBoundary);
    let blit = device.supportsCounterSampling(MTLCounterSamplingPoint::AtBlitBoundary);
    select_mode(stage, draw, dispatch, blit).ok_or(TimestampRejection::SamplingPointsUnavailable {
        stage,
        draw,
        dispatch,
        blit,
    })
}

fn select_mode(stage: bool, draw: bool, dispatch: bool, blit: bool) -> Option<SamplingMode> {
    if stage {
        Some(SamplingMode::Stage)
    } else if draw && dispatch && blit {
        Some(SamplingMode::Command)
    } else {
        None
    }
}

fn timestamp_counter_set(
    device: &ProtocolObject<dyn MTLDevice>,
) -> Result<Retained<ProtocolObject<dyn MTLCounterSet>>, TimestampRejection> {
    if !device.respondsToSelector(objc2::sel!(counterSets)) {
        return Err(TimestampRejection::MissingCounterSetSelector);
    }
    device
        .counterSets()
        .ok_or(TimestampRejection::TimestampCounterSetUnavailable)?
        .iter()
        .find(|set| {
            set.name().isEqualToString(
                // SAFETY: reading the extern static Metal exports; it holds an
                // immutable NSString that lives for the process lifetime.
                unsafe { MTLCommonCounterSetTimestamp },
            )
        })
        .ok_or(TimestampRejection::TimestampCounterSetUnavailable)
}

pub(crate) fn supports_timestamps(device: &ProtocolObject<dyn MTLDevice>) -> bool {
    supported_mode(device).is_ok() && timestamp_counter_set(device).is_ok()
}

impl TimestampSupport {
    pub(crate) fn new(device: &ProtocolObject<dyn MTLDevice>) -> Result<Self, TimestampRejection> {
        let mode = supported_mode(device)?;
        let counter_set = timestamp_counter_set(device)?;
        if !device.respondsToSelector(objc2::sel!(sampleTimestamps:gpuTimestamp:)) {
            return Err(TimestampRejection::MissingClockSelector);
        }
        let calibration = calibration::measure(device)?;
        let scratch = if mode == SamplingMode::Stage {
            let value = device
                .newBufferWithLength_options(4, MTLResourceOptions::StorageModePrivate)
                .ok_or(TimestampRejection::ScratchAllocationFailed)?;
            Some(MetalBuffer::new(value, None))
        } else {
            None
        };
        tracing::debug!(
            target: "acacia_rhi_metal::timestamps",
            period_picoseconds = calibration.period_picoseconds.get(),
            spread_ppm = calibration.spread_ppm,
            minimum_cpu_span_ns = calibration.minimum_cpu_span_ns,
            minimum_gpu_span = calibration.minimum_gpu_span,
            samples = calibration::SAMPLE_COUNT,
            "measured inferred timestamp period"
        );
        Ok(Self {
            counter_set,
            mode,
            calibration,
            scratch,
        })
    }

    fn create_query(
        &self,
        device: &MetalDevice,
        descriptor: &QuerySetDescriptor,
    ) -> RhiResult<NativeQuerySet> {
        let native = MTLCounterSampleBufferDescriptor::new();
        native.setCounterSet(Some(&self.counter_set));
        native.setStorageMode(MTLStorageMode::Shared);
        native.setLabel(&NSString::from_str(
            descriptor.label.as_deref().unwrap_or("timestamp queries"),
        ));
        // SAFETY: the core descriptor validated a positive count. Allocation is allowed
        // to fail if the device's counter storage cannot hold this requested count.
        unsafe {
            native.setSampleCount(descriptor.count as usize);
        }
        let value = device
            .native
            .newCounterSampleBufferWithDescriptor_error(&native)
            .map_err(|error| backend_error("timestamp_allocation", error.to_string()))?;
        Ok(NativeQuerySet {
            storage: NativeQueryStorage::Timestamp(NativeTimestampQueries {
                buffer: MetalCounterSampleBuffer::new(value),
                last_writes: Arc::new(Mutex::new(vec![None; descriptor.count as usize])),
            }),
            descriptor: Arc::new(descriptor.clone()),
        })
    }
}

impl MetalDevice {
    pub(crate) fn create_timestamp_queries(
        &self,
        descriptor: &QuerySetDescriptor,
    ) -> RhiResult<NativeQuerySet> {
        self.timestamps
            .as_ref()
            .ok_or(RhiError::Unsupported {
                operation: "Metal timestamp queries",
            })?
            .create_query(self, descriptor)
    }

    pub(crate) fn read_timestamps_impl(
        &self,
        request: &TimestampReadback,
    ) -> RhiResult<Option<TimestampResults>> {
        self.check_lost()?;
        let query = self.query_sets.lock().get(request.query_set)?.clone();
        request.validate(&query.descriptor, self.submissions.lock().latest_submitted)?;
        let NativeQueryStorage::Timestamp(samples) = &query.storage else {
            return Err(RhiError::InvalidDescriptor {
                object: "timestamp readback",
                reason: "query set is not a timestamp sample buffer".into(),
            });
        };
        validate_sample_submissions(&samples.last_writes.lock(), request)?;
        let progress = self.poll_impl(PollMode::Poll)?;
        if progress
            .latest_completed
            .is_none_or(|completed| completed < request.after)
        {
            return Ok(None);
        }
        let count = (request.range.end - request.range.start) as usize;
        // SAFETY: validate checked the nonempty range against this counter buffer's
        // descriptor. Poll proved completion without waiting. The API contract requires
        // the caller retain these query slots without reuse until this result is consumed.
        let data = unsafe {
            samples
                .buffer
                .resolveCounterRange(NSRange::new(request.range.start as usize, count))
        }
        .ok_or_else(|| backend_error("timestamp_resolve", "counter resolution returned no data"))?;
        if count.checked_mul(8) != Some(data.length()) {
            return Err(backend_error(
                "timestamp_resolve",
                "counter result length does not match the requested range",
            ));
        }
        let values = decode_results(&data.to_vec(), count)?;
        Ok(Some(TimestampResults {
            values,
            valid_bits: None,
        }))
    }

    pub(crate) fn mark_timestamp_writes(&self, submission: &OrderedSubmission, id: SubmissionId) {
        let queries = self.query_sets.lock();
        let mark = |handle, indices: &[Option<u32>]| {
            if let Ok(query) = queries.get(handle)
                && let NativeQueryStorage::Timestamp(samples) = &query.storage
            {
                let mut writes = samples.last_writes.lock();
                for index in indices.iter().flatten() {
                    if let Some(slot) = writes.get_mut(*index as usize) {
                        *slot = Some(id);
                    }
                }
            }
        };
        for operation in submission
            .packets
            .iter()
            .flat_map(|packet| &packet.operations)
        {
            match operation {
                FrameOperation::Transfer(packet) => {
                    for command in &packet.commands {
                        if let TransferCommand::WriteTimestamp {
                            query_set,
                            query_index,
                        } = command
                        {
                            mark(*query_set, &[Some(*query_index)]);
                        }
                    }
                }
                FrameOperation::Render(packet) => {
                    if let Some(writes) = packet.descriptor.timestamp_writes {
                        mark(
                            writes.query_set,
                            &[writes.beginning_of_pass, writes.end_of_pass],
                        );
                    }
                }
                FrameOperation::Compute(packet) => {
                    if let Some(writes) = packet.timestamp_writes {
                        mark(
                            writes.query_set,
                            &[writes.beginning_of_pass, writes.end_of_pass],
                        );
                    }
                }
            }
        }
    }
}

fn validate_sample_submissions(
    last_writes: &[Option<SubmissionId>],
    request: &TimestampReadback,
) -> RhiResult<()> {
    for index in request.range.clone() {
        match last_writes.get(index as usize).copied().flatten() {
            Some(written) if written <= request.after => {}
            Some(_) => {
                return Err(RhiError::InvalidDescriptor {
                    object: "timestamp readback",
                    reason: "a requested slot was rewritten after the requested submission".into(),
                });
            }
            None => {
                return Err(RhiError::InvalidDescriptor {
                    object: "timestamp readback",
                    reason: "a requested slot has not been submitted".into(),
                });
            }
        }
    }
    Ok(())
}

fn decode_results(bytes: &[u8], count: usize) -> RhiResult<Vec<u64>> {
    if count.checked_mul(8) != Some(bytes.len()) {
        return Err(backend_error(
            "timestamp_resolve",
            "counter result length does not match the requested range",
        ));
    }
    bytes
        .as_chunks::<8>()
        .0
        .iter()
        .map(|bytes| {
            let value = u64::from_ne_bytes(*bytes);
            if value == 0 || value == u64::MAX {
                Err(backend_error(
                    "timestamp_resolve",
                    "counter sample is zero or contains MTLCounterErrorValue",
                ))
            } else {
                Ok(value)
            }
        })
        .collect()
}

pub(super) fn backend_error(code: &str, message: impl Into<String>) -> RhiError {
    RhiError::Backend {
        backend: BackendId::METAL,
        code: code.into(),
        message: message.into(),
    }
}

#[cfg(test)]
#[path = "../tests/macos/timestamps/mod.rs"]
mod tests;
