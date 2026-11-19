use crate::{AudioError, AudioMemory, AudioMemoryCategory, memory::MemoryReservation};

pub(super) fn reserve(
    memory: &AudioMemory,
    owner: usize,
    arrays: impl IntoIterator<Item = (usize, usize)>,
) -> Result<MemoryReservation, AudioError> {
    let bytes = arrays
        .into_iter()
        .try_fold(owner, |total, (count, element)| {
            count.checked_mul(element)?.checked_add(total)
        })
        .filter(|bytes| *bytes <= isize::MAX as usize)
        .ok_or(AudioError::InvalidParameter {
            name: "audio command storage",
            reason: "capacity exceeds the addressable range",
        })?;
    memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)
}

impl super::VoiceGroup {
    pub(crate) fn reserve(
        count: usize,
        memory: &AudioMemory,
    ) -> Result<MemoryReservation, AudioError> {
        reserve(
            memory,
            0,
            [(count, size_of::<Option<super::AudioCommand>>())],
        )
    }
}

impl super::VoiceTransition {
    pub(crate) fn reserve(
        voices: usize,
        old: usize,
        memory: &AudioMemory,
    ) -> Result<MemoryReservation, AudioError> {
        reserve(
            memory,
            size_of::<Self>(),
            [
                (
                    voices,
                    size_of::<Option<crate::mixer::state::ActiveVoice>>(),
                ),
                (old, size_of::<crate::VoiceId>()),
            ],
        )
    }
}
