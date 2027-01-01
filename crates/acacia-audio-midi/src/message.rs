use acacia_audio_core::AudioError;

/// One complete MIDI 1.0 message, including its status byte. SysEx includes
/// F0/F7; interleaved real-time messages are delivered separately by the decoder.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct MidiMessage(Box<[u8]>);

impl<'de> serde::Deserialize<'de> for MidiMessage {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let bytes = <Box<[u8]> as serde::Deserialize<'de>>::deserialize(deserializer)?;
        validate(&bytes).map_err(serde::de::Error::custom)?;
        Ok(Self(bytes))
    }
}

impl MidiMessage {
    /// The most bytes one message holds.
    pub const MAX_BYTES: usize = 1_048_576;

    pub fn new(bytes: &[u8]) -> Result<Self, AudioError> {
        validate(bytes)?;
        Ok(Self(bytes.into()))
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn status(&self) -> u8 {
        self.0[0]
    }

    /// Zero-based channel, or None for system messages.
    pub fn channel(&self) -> Option<u8> {
        (self.status() < 0xf0).then_some(self.status() & 0x0f)
    }

    pub fn is_sys_ex(&self) -> bool {
        self.status() == 0xf0
    }
}

pub fn validate(bytes: &[u8]) -> Result<(), AudioError> {
    if bytes.is_empty() || bytes.len() > MidiMessage::MAX_BYTES {
        return Err(super::invalid("message length must be 1..=1048576 bytes"));
    }
    let data = if bytes[0] == 0xf0 {
        if bytes.len() < 2 || bytes.last() != Some(&0xf7) {
            return Err(super::invalid("SysEx must end with F7"));
        }
        &bytes[1..bytes.len() - 1]
    } else {
        if length(bytes[0]) != Some(bytes.len()) {
            return Err(super::invalid("invalid status or message length"));
        }
        &bytes[1..]
    };
    if data.iter().any(|byte| *byte >= 0x80) {
        return Err(super::invalid("data bytes must be seven-bit values"));
    }
    Ok(())
}

pub(super) fn length(status: u8) -> Option<usize> {
    match status {
        0x80..=0xbf | 0xe0..=0xef | 0xf2 => Some(3),
        0xc0..=0xdf | 0xf1 | 0xf3 => Some(2),
        0xf6 | 0xf8 | 0xfa..=0xfc | 0xfe | 0xff => Some(1),
        _ => None,
    }
}
