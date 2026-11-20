use cpal::{SampleFormat, SupportedStreamConfig, SupportedStreamConfigRange};

pub(crate) fn sample_format_rank(format: SampleFormat) -> Option<u8> {
    if format == SampleFormat::F32 {
        return Some(0);
    }
    // The shared Apple I/O unit and browser output accept float PCM directly.
    #[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
    return match format {
        SampleFormat::F64 => Some(1),
        SampleFormat::I32 => Some(2),
        SampleFormat::I24 => Some(3),
        SampleFormat::I16 => Some(4),
        SampleFormat::I64 => Some(5),
        SampleFormat::U32 => Some(6),
        SampleFormat::U24 => Some(7),
        SampleFormat::U16 => Some(8),
        SampleFormat::U64 => Some(9),
        SampleFormat::I8 => Some(10),
        SampleFormat::U8 => Some(11),
        _ => None,
    };
    #[cfg(any(target_os = "ios", target_arch = "wasm32"))]
    None
}

pub(crate) fn config_at_rate(
    sample_rate: u32,
    channels: u16,
    default: SupportedStreamConfig,
    supported: &[SupportedStreamConfigRange],
) -> Option<SupportedStreamConfig> {
    if sample_rate == 0 {
        return None;
    }
    supported
        .iter()
        .filter_map(|config| config.try_with_sample_rate(sample_rate))
        .chain((default.sample_rate() == sample_rate).then_some(default))
        .filter(|config| (1..=64).contains(&config.channels()))
        .filter_map(|config| sample_format_rank(config.sample_format()).map(|rank| (config, rank)))
        .min_by_key(|(config, rank)| (config.channels() != channels, *rank))
        .map(|(config, _)| config)
}
test_access! {

pub(crate) fn select_stream_config(
    requested_sample_rate: u32,
    default: SupportedStreamConfig,
    supported: &[SupportedStreamConfigRange],
) -> Option<SupportedStreamConfig> {
    config_at_rate(
        requested_sample_rate,
        default.channels(),
        default,
        supported,
    )
    .or_else(|| {
        config_at_rate(
            default.sample_rate(),
            default.channels(),
            default,
            supported,
        )
    })
}
}

#[cfg(test)]
#[path = "tests/device_config.rs"]
pub(crate) mod tests;
