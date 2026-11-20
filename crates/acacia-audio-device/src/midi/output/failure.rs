use acacia_audio_core::AudioError;
use acacia_audio_core::memory::MemoryReservation;
use std::borrow::Cow;

pub(crate) struct Failure {
    text: Cow<'static, str>,
    _storage: Option<MemoryReservation>,
}

impl Failure {
    pub(crate) fn literal(text: &'static str) -> Self {
        Self {
            text: Cow::Borrowed(text),
            _storage: None,
        }
    }
    test_access! {

        pub(crate) fn new(error: &AudioError, owner: &MemoryReservation) -> Self {
            let (text, storage) = acacia_audio_core::memory::error::message(
                error,
                owner,
                "MIDI failure; error detail exceeded the audio memory budget",
            );
            Self {
                text,
                _storage: storage,
            }
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.text
    }
}

#[cfg(test)]
#[path = "../../tests/midi/output_failure.rs"]
pub(crate) mod tests;
