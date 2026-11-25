use super::transition_runtime::PendingTransition;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use acacia_audio_event_model::EventLayer;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

pub(super) struct PreparedLayer {
    pub value: EventLayer,
    _storage: MemoryReservation,
}

impl PreparedLayer {
    pub fn copy(
        layer: Option<&EventLayer>,
        memory: &AudioMemory,
    ) -> Result<Option<Arc<Self>>, AudioError> {
        layer
            .map(|layer| {
                let bytes = layer
                    .clip
                    .len()
                    .checked_add(acacia_audio_core::memory::arc_storage_bytes::<Self>())
                    .filter(|bytes| *bytes <= isize::MAX as usize)
                    .ok_or_else(|| {
                        acacia_audio_event_model::parameter_value::invalid(
                            "transition instrument storage exceeds the addressable range",
                        )
                    })?;
                let storage = memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)?;
                Ok(Arc::new(Self {
                    value: layer.clone(),
                    _storage: storage,
                }))
            })
            .transpose()
    }
}

impl Deref for PreparedLayer {
    type Target = EventLayer;
    fn deref(&self) -> &EventLayer {
        &self.value
    }
}

pub(super) struct PreviousTransition {
    pub value: Option<PendingTransition>,
    _storage: MemoryReservation,
}

impl PreviousTransition {
    pub fn reserve(memory: &AudioMemory) -> Result<MemoryReservation, AudioError> {
        memory.reserve(AudioMemoryCategory::Dsp, size_of::<Self>() as u64)
    }

    pub fn new(value: PendingTransition, storage: MemoryReservation) -> Box<Self> {
        Box::new(Self {
            value: Some(value),
            _storage: storage,
        })
    }
}

impl Deref for PreviousTransition {
    type Target = PendingTransition;
    fn deref(&self) -> &PendingTransition {
        self.value.as_ref().expect("retained predecessor")
    }
}

impl DerefMut for PreviousTransition {
    fn deref_mut(&mut self) -> &mut PendingTransition {
        self.value.as_mut().expect("retained predecessor")
    }
}
