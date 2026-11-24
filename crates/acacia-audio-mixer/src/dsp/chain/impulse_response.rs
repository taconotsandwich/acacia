use crate::dsp::chain::preparation::PreparedEffectInternal;

use acacia_audio_core::AudioClip;
use acacia_audio_core::AudioClipData;
use acacia_audio_core::AudioError;
use acacia_audio_core::RenderLimits;
use acacia_audio_effects::DspEffectConfig;

use super::PreparedEffect;
use acacia_audio_core::memory::AudioMemoryInternal;

pub fn prepare_impulse_clip(
    config: &DspEffectConfig,
    clip: &AudioClip,
    limits: RenderLimits,
    rate: u32,
    layout: &acacia_audio_core::SpeakerLayout,
    memory: &acacia_audio_core::AudioMemory,
) -> Result<PreparedEffect, AudioError> {
    let AudioClipData::Buffer(samples) = &clip.data else {
        return Err(AudioError::Decode(
            "impulse response must be imported as buffered audio".into(),
        ));
    };
    if clip.sample_rate == 0
        || clip.channels == 0
        || usize::from(clip.channels) > acacia_audio_core::MAX_AUDIO_CHANNELS
        || samples.len() % usize::from(clip.channels) != 0
    {
        return Err(AudioError::InvalidClipMetadata);
    }
    if layout.channels() != limits.out_channels {
        return Err(AudioError::InvalidClipMetadata);
    }
    let channels = usize::from(clip.channels);
    if channels != 1 && channels != limits.out_channels {
        return Err(AudioError::InvalidParameter {
            name: "impulse response",
            reason: "must be mono or match the effect channel count",
        });
    }
    let source = clip.speaker_layout()?;
    let _matrix_storage;
    let matrix = if channels > 1 && source != *layout {
        if let (Some(source), Some(destination)) = (source.speakers(), layout.speakers())
            && !destination.iter().all(|speaker| source.contains(speaker))
        {
            return Err(AudioError::InvalidParameter {
                name: "impulse response",
                reason: "named impulse speakers must match the effect layout",
            });
        }
        _matrix_storage = Some(memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            (source.channels() * layout.channels() * size_of::<f32>()) as u64,
        )?);
        Some(acacia_audio_core::ChannelMixMatrix::for_layouts(
            &source, layout,
        ))
    } else {
        _matrix_storage = None;
        None
    };
    let mut _conversion_storage = None;
    let mut resampled;
    let samples = if clip.sample_rate == rate && matrix.is_none() {
        samples.as_ref()
    } else {
        let too_large = || AudioError::InvalidParameter {
            name: "impulse response",
            reason: "converted storage exceeds the addressable range",
        };
        let frames = (samples.len() / channels) as u64;
        let frames = frames
            .checked_mul(u64::from(rate))
            .ok_or_else(too_large)?
            .div_ceil(u64::from(clip.sample_rate));
        let frames = usize::try_from(frames).map_err(|_| too_large())?;
        let count = frames.checked_mul(channels).ok_or_else(too_large)?;
        let bytes = count
            .checked_mul(size_of::<f32>())
            .filter(|bytes| *bytes <= isize::MAX as usize)
            .ok_or_else(too_large)?;
        _conversion_storage =
            Some(memory.reserve(acacia_audio_core::AudioMemoryCategory::Dsp, bytes as u64)?);
        resampled = Vec::with_capacity(count);
        acacia_audio_core::resample::convert_source_format_into(
            samples,
            acacia_audio_core::resample::ResampleSpec {
                mix_matrix: matrix.as_ref(),
                render_samples: true,
                history: &[],
                input_channels: channels,
                source_rate: f64::from(clip.sample_rate).into(),
                output_rate: rate,
                source_phase: 0.0,
                output_channels: channels,
                max_output_frames: frames,
            },
            &mut resampled,
            &mut acacia_audio_core::resample::ResampleScratch::new(memory)?,
        );
        &resampled
    };
    let (effect, error) = config.build_with_ir(
        limits.max_frames,
        limits.out_channels,
        rate,
        Some((samples, usize::from(clip.channels))),
        memory,
    )?;
    if let Some(error) = error {
        return Err(error);
    }
    PreparedEffect::configured(effect, config, limits, rate, memory)?
        .with_impulse(samples, channels)
}
