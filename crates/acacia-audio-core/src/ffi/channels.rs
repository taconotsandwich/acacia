use acacia_scripting_core::abi::{self, In};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::{FfiAudioMixMatrix, FfiAudioSpeakerLayout, StatusCode};

use super::status_from_audio_error;
use crate::{ChannelMixMatrix, Speaker, SpeakerLayout};

/// Copies the mix matrix a script passed, or `None` for a null matrix.
///
/// # Safety
///
/// A non-null `matrix` has gains that are null or point to `gain_count`
/// readable floats.
pub unsafe fn resolve_matrix(
    matrix: In<'_, FfiAudioMixMatrix>,
) -> Result<Option<ChannelMixMatrix>, crate::AudioError> {
    let Some(matrix) = matrix else {
        return Ok(None);
    };
    if matrix.gain_count as usize > crate::MAX_AUDIO_CHANNELS * crate::MAX_AUDIO_CHANNELS {
        return Err(crate::channels::invalid("matrix exceeds channel capacity"));
    }
    // SAFETY: the caller's contract covers the gain array.
    let gains = unsafe { abi::slice(matrix.gains, matrix.gain_count) }.map_err(|_| {
        crate::channels::invalid("matrix gain storage is null, misaligned, or too large")
    })?;
    ChannelMixMatrix::new(
        matrix.input_channels,
        matrix.output_channels,
        gains.to_vec(),
    )
    .map(Some)
}

impl TryFrom<FfiAudioSpeakerLayout> for SpeakerLayout {
    type Error = crate::AudioError;

    fn try_from(value: FfiAudioSpeakerLayout) -> Result<Self, Self::Error> {
        if value.speaker_count == 0 {
            return Self::discrete(value.channels);
        }
        if value.speaker_count != value.channels
            || usize::from(value.speaker_count) > Speaker::ALL.len()
        {
            return Err(crate::channels::invalid(
                "speaker count must equal channel count and be at most 18",
            ));
        }
        Self::new(
            value.speakers[..usize::from(value.speaker_count)]
                .iter()
                .map(|id| Speaker::from_id(*id))
                .collect::<Result<_, _>>()?,
        )
    }
}

impl From<&SpeakerLayout> for FfiAudioSpeakerLayout {
    fn from(layout: &SpeakerLayout) -> Self {
        let mut value = Self {
            channels: layout.channels() as u16,
            speaker_count: 0,
            speakers: [0; 18],
        };
        if let Some(speakers) = layout.speakers() {
            value.speaker_count = speakers.len() as u16;
            for (destination, speaker) in value.speakers.iter_mut().zip(speakers) {
                *destination = *speaker as u8;
            }
        }
        value
    }
}

pub fn layout(
    arg: &'static str,
    value: In<'_, FfiAudioSpeakerLayout>,
) -> Result<SpeakerLayout, StatusCode> {
    let value = abi::required(value).map_err(|err| report(arg, err))?;
    SpeakerLayout::try_from(*value).map_err(status_from_audio_error)
}
