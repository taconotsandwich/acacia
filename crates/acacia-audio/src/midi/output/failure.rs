use crate::AudioError;
use crate::memory::MemoryReservation;
use std::borrow::Cow;
use std::fmt::Write;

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

    pub(crate) fn new(error: &AudioError, owner: &MemoryReservation) -> Self {
        let mut size = Length(0);
        if write!(&mut size, "{error}").is_err() {
            return Self::literal("MIDI failure; error text exceeded the addressable range");
        }
        let Ok(storage) = owner.reserve_additional(size.0 as u64) else {
            return Self::literal("MIDI failure; error detail exceeded the audio memory budget");
        };
        let mut text = String::with_capacity(size.0);
        write!(&mut text, "{error}").expect("writing audio error text to a String");
        Self {
            text: Cow::Owned(text),
            _storage: Some(storage),
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.text
    }
}

struct Length(usize);

impl Write for Length {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        self.0 = self.0.checked_add(text.len()).ok_or(std::fmt::Error)?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/midi/output_failure.rs"]
mod tests;
