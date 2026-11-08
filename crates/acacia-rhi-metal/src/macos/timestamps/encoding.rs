use acacia_rhi::{QuerySetHandle, RhiError, RhiResult, TimestampWrites};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_foundation::NSRange;
use objc2_metal::{
    MTLBlitCommandEncoder, MTLBlitPassDescriptor, MTLCommandBuffer, MTLCommandEncoder,
    MTLComputeCommandEncoder, MTLComputePassDescriptor, MTLRenderCommandEncoder,
    MTLRenderPassDescriptor,
};

use super::{SamplingMode, backend_error};
use crate::macos::{
    device::MetalDevice,
    resources::{MetalCounterSampleBuffer, NativeQueryStorage},
};

// MTLCounterDontSample is NSUIntegerMax in Metal's headers.
const DONT_SAMPLE: usize = usize::MAX;

impl MetalDevice {
    fn timestamp_buffer(
        &self,
        query_set: QuerySetHandle,
        indices: &[Option<u32>],
    ) -> RhiResult<MetalCounterSampleBuffer> {
        let query = self.query_sets.lock().get(query_set)?.clone();
        if indices
            .iter()
            .flatten()
            .any(|index| *index >= query.descriptor.count)
        {
            return Err(RhiError::InvalidDescriptor {
                object: "timestamp write",
                reason: "sample index exceeds the query set".into(),
            });
        }
        match query.storage {
            NativeQueryStorage::Timestamp(samples) => Ok(samples.buffer),
            NativeQueryStorage::Occlusion(_) => Err(RhiError::InvalidDescriptor {
                object: "timestamp write",
                reason: "query set is not a timestamp sample buffer".into(),
            }),
        }
    }

    pub(crate) fn stage_timestamps(&self) -> bool {
        self.timestamps
            .as_ref()
            .is_some_and(|support| support.mode == SamplingMode::Stage)
    }

    pub(crate) fn has_stage_timestamp_writes(&self, writes: Option<TimestampWrites>) -> bool {
        self.stage_timestamps()
            && writes.is_some_and(|writes| {
                writes.beginning_of_pass.is_some() || writes.end_of_pass.is_some()
            })
    }

    pub(crate) fn encode_stage_timestamp(
        &self,
        command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
        query_set: QuerySetHandle,
        index: u32,
    ) -> RhiResult<()> {
        let support = self
            .timestamps
            .as_ref()
            .filter(|support| support.mode == SamplingMode::Stage)
            .ok_or(RhiError::Unsupported {
                operation: "Metal stage timestamp marker",
            })?;
        let buffer = self.timestamp_buffer(query_set, &[Some(index)])?;
        let descriptor = MTLBlitPassDescriptor::new();
        // SAFETY: attachment zero is present in every Metal blit pass. The index was
        // checked against this sample buffer; the other index is Metal's omission sentinel.
        unsafe {
            let attachment = descriptor
                .sampleBufferAttachments()
                .objectAtIndexedSubscript(0);
            attachment.setSampleBuffer(Some(&buffer));
            attachment.setStartOfEncoderSampleIndex(DONT_SAMPLE);
            attachment.setEndOfEncoderSampleIndex(index as usize);
        }
        let encoder = command_buffer
            .blitCommandEncoderWithDescriptor(&descriptor)
            .ok_or_else(|| {
                backend_error(
                    "timestamp_encoder",
                    "Metal did not create a timestamp blit encoder",
                )
            })?;
        // Some Metal drivers omit counter writes for empty encoders. Real private scratch
        // work keeps the stage boundary observable. A blit fill requires four-byte alignment.
        // The device retains this scratch buffer,
        // and ordinary command buffers retain the resources they use through completion.
        encoder.fillBuffer_range_value(
            support
                .scratch
                .as_ref()
                .expect("stage mode owns scratch")
                .argument(),
            NSRange::new(0, 4),
            0,
        );
        encoder.endEncoding();
        Ok(())
    }

    pub(crate) fn encode_blit_timestamp(
        &self,
        encoder: &ProtocolObject<dyn MTLBlitCommandEncoder>,
        query_set: QuerySetHandle,
        index: u32,
    ) -> RhiResult<()> {
        self.require_command_timestamps()?;
        let buffer = self.timestamp_buffer(query_set, &[Some(index)])?;
        // SAFETY: command mode requires AtBlitBoundary, and timestamp_buffer checked
        // the index and retained the same-device sample buffer for this call.
        unsafe {
            encoder.sampleCountersInBuffer_atSampleIndex_withBarrier(&buffer, index as usize, true);
        }
        Ok(())
    }

    fn require_command_timestamps(&self) -> RhiResult<()> {
        if self
            .timestamps
            .as_ref()
            .is_some_and(|support| support.mode == SamplingMode::Command)
        {
            Ok(())
        } else {
            Err(RhiError::Unsupported {
                operation: "Metal command-boundary timestamps",
            })
        }
    }

    pub(crate) fn configure_render_timestamps(
        &self,
        descriptor: &MTLRenderPassDescriptor,
        writes: Option<TimestampWrites>,
    ) -> RhiResult<()> {
        let Some(writes) = writes.filter(|_| self.stage_timestamps()) else {
            return Ok(());
        };
        let buffer = self.timestamp_buffer(
            writes.query_set,
            &[writes.beginning_of_pass, writes.end_of_pass],
        )?;
        // SAFETY: attachment zero exists; indices are in range or the documented
        // omission sentinel. Stage mode was queried from this device, independently
        // from its command-boundary sampling capabilities.
        unsafe {
            let attachment = descriptor
                .sampleBufferAttachments()
                .objectAtIndexedSubscript(0);
            attachment.setSampleBuffer(Some(&buffer));
            attachment.setStartOfVertexSampleIndex(
                writes
                    .beginning_of_pass
                    .map_or(DONT_SAMPLE, |index| index as usize),
            );
            attachment.setEndOfVertexSampleIndex(DONT_SAMPLE);
            attachment.setStartOfFragmentSampleIndex(DONT_SAMPLE);
            attachment.setEndOfFragmentSampleIndex(
                writes
                    .end_of_pass
                    .map_or(DONT_SAMPLE, |index| index as usize),
            );
        }
        Ok(())
    }

    pub(crate) fn compute_timestamp_descriptor(
        &self,
        writes: Option<TimestampWrites>,
    ) -> RhiResult<Option<Retained<MTLComputePassDescriptor>>> {
        let Some(writes) = writes.filter(|_| self.stage_timestamps()) else {
            return Ok(None);
        };
        let buffer = self.timestamp_buffer(
            writes.query_set,
            &[writes.beginning_of_pass, writes.end_of_pass],
        )?;
        let descriptor = MTLComputePassDescriptor::new();
        // SAFETY: attachment zero exists; indices were bounded against the query
        // count, and stage mode supports these encoder-boundary samples.
        unsafe {
            let attachment = descriptor
                .sampleBufferAttachments()
                .objectAtIndexedSubscript(0);
            attachment.setSampleBuffer(Some(&buffer));
            attachment.setStartOfEncoderSampleIndex(
                writes
                    .beginning_of_pass
                    .map_or(DONT_SAMPLE, |index| index as usize),
            );
            attachment.setEndOfEncoderSampleIndex(
                writes
                    .end_of_pass
                    .map_or(DONT_SAMPLE, |index| index as usize),
            );
        }
        Ok(Some(descriptor))
    }

    pub(crate) fn sample_render_boundary(
        &self,
        encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
        writes: Option<TimestampWrites>,
        beginning: bool,
    ) -> RhiResult<()> {
        let Some(writes) = writes.filter(|_| !self.stage_timestamps()) else {
            return Ok(());
        };
        let Some(index) = (if beginning {
            writes.beginning_of_pass
        } else {
            writes.end_of_pass
        }) else {
            return Ok(());
        };
        self.require_command_timestamps()?;
        let buffer = self.timestamp_buffer(writes.query_set, &[Some(index)])?;
        // SAFETY: command mode requires AtDrawBoundary and the index is bounded.
        unsafe {
            encoder.sampleCountersInBuffer_atSampleIndex_withBarrier(&buffer, index as usize, true);
        }
        Ok(())
    }

    pub(crate) fn sample_compute_boundary(
        &self,
        encoder: &ProtocolObject<dyn MTLComputeCommandEncoder>,
        writes: Option<TimestampWrites>,
        beginning: bool,
    ) -> RhiResult<()> {
        let Some(writes) = writes.filter(|_| !self.stage_timestamps()) else {
            return Ok(());
        };
        let Some(index) = (if beginning {
            writes.beginning_of_pass
        } else {
            writes.end_of_pass
        }) else {
            return Ok(());
        };
        self.require_command_timestamps()?;
        let buffer = self.timestamp_buffer(writes.query_set, &[Some(index)])?;
        // SAFETY: command mode requires AtDispatchBoundary and the index is bounded.
        unsafe {
            encoder.sampleCountersInBuffer_atSampleIndex_withBarrier(&buffer, index as usize, true);
        }
        Ok(())
    }
}
