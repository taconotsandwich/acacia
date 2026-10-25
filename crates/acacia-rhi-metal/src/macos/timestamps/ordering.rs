use acacia_rhi::{RhiError, RhiResult};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_metal::{MTLCommandBuffer, MTLDevice, MTLEvent, MTLSharedEvent};

use super::backend_error;

/// Ordering state belongs to exactly one native command buffer.
#[derive(Default)]
pub(crate) struct TimestampOrdering {
    event: Option<Retained<ProtocolObject<dyn MTLSharedEvent>>>,
    value: u64,
    ordinary_work: bool,
}

impl TimestampOrdering {
    pub(crate) fn mark_ordinary_work(&mut self) {
        self.ordinary_work = true;
    }

    pub(crate) fn before_sampling(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
    ) -> RhiResult<()> {
        if self.ordinary_work {
            self.synchronize(device, command_buffer)?;
        }
        Ok(())
    }

    pub(crate) fn before_resolve(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
    ) -> RhiResult<()> {
        self.synchronize(device, command_buffer)
    }

    fn synchronize(
        &mut self,
        device: &ProtocolObject<dyn MTLDevice>,
        command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
    ) -> RhiResult<()> {
        let value = self
            .value
            .checked_add(1)
            .ok_or(RhiError::ResourceExhausted {
                reason: "Metal timestamp ordering value space is exhausted".into(),
            })?;
        if self.event.is_none() {
            self.event = Some(device.newSharedEvent().ok_or_else(|| {
                backend_error(
                    "timestamp_ordering",
                    "Metal did not allocate an ordering event",
                )
            })?);
        }
        let event = self.event.as_ref().expect("ordering event was allocated");
        let native = ProtocolObject::<dyn MTLEvent>::from_ref(&**event);
        // Callers end every active encoder before entering this boundary. Metal
        // signals after preceding work, then holds later passes until that value.
        // This orders opaque counter writes without a CPU wait or another submit.
        debug_assert!(command_buffer.retainedReferences());
        command_buffer.encodeSignalEvent_value(native, value);
        command_buffer.encodeWaitForEvent_value(native, value);
        self.value = value;
        self.ordinary_work = false;
        Ok(())
    }

    pub(crate) fn into_event(self) -> Option<Retained<ProtocolObject<dyn MTLSharedEvent>>> {
        self.event
    }
}
