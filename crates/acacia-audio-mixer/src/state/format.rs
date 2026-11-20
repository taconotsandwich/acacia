use acacia_audio_core::{AudioClip, AudioClipData, AudioError};
const MAX_SOURCE_CHANNELS: u16 = acacia_audio_core::MAX_AUDIO_CHANNELS as u16;
const MAX_RATE_RATIO: f32 = 4.0;
pub fn validate_clip(clip: &AudioClip, output_sample_rate: u32) -> Result<(), AudioError> {
    if !clip.load_type_matches_data() {
        return Err(AudioError::InvalidClipMetadata);
    }
    validate_render_format(clip.sample_rate, clip.channels, output_sample_rate)?;
    if let AudioClipData::Buffer(data) = &clip.data {
        let channels = usize::from(clip.channels);
        if data.len() % channels != 0 {
            return Err(AudioError::InvalidClipMetadata);
        }
    }
    Ok(())
}

pub fn validate_render_format(
    sample_rate: u32,
    channels: u16,
    output_sample_rate: u32,
) -> Result<(), AudioError> {
    if channels == 0 || sample_rate == 0 {
        return Err(AudioError::InvalidClipMetadata);
    }
    if channels > MAX_SOURCE_CHANNELS {
        return Err(AudioError::TooManyChannels {
            channels,
            max_channels: MAX_SOURCE_CHANNELS,
        });
    }
    let ratio = f64::from(sample_rate) / f64::from(output_sample_rate.max(1));
    if ratio > f64::from(MAX_RATE_RATIO) {
        return Err(AudioError::SampleRateRatioExceeded {
            ratio,
            max_ratio: MAX_RATE_RATIO,
        });
    }
    Ok(())
}
