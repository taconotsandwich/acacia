use super::*;

/// A WAVE_FORMAT_EXTENSIBLE format chunk of 32-bit float samples.
fn extensible(channels: u16, mask: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend(0xfffe_u16.to_le_bytes());
    bytes.extend(channels.to_le_bytes());
    bytes.extend(48_000_u32.to_le_bytes());
    bytes.extend((48_000 * u32::from(channels) * 4).to_le_bytes());
    bytes.extend((channels * 4).to_le_bytes());
    bytes.extend(32_u16.to_le_bytes());
    bytes.extend(22_u16.to_le_bytes());
    bytes.extend(32_u16.to_le_bytes());
    bytes.extend(mask.to_le_bytes());
    bytes.extend(3_u16.to_le_bytes());
    bytes.extend([0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]);
    bytes
}

#[test]
fn extensible_formats_accept_a_mask_naming_exactly_their_channels() {
    for (channels, mask) in [(2, 0x3), (6, 0x60f), (1, 1 << 17), (2, 0)] {
        let format = WavFormat::parse(&extensible(channels, mask), 40).unwrap();
        assert_eq!(
            (format.channels, format.sample_rate, format.bytes_per_sample),
            (channels, 48_000, 4)
        );
        #[cfg(feature = "wav")]
        assert_eq!(format.speaker_mask, mask);
    }
}

#[test]
fn extensible_masks_with_a_wrong_count_or_unknown_speakers_are_rejected() {
    for (channels, mask) in [(2, 0x7), (2, 0x1), (6, 0x3f << 13), (2, (1 << 31) | 1), (1, 1 << 18)] {
        assert!(
            WavFormat::parse(&extensible(channels, mask), 40).is_err(),
            "channels={channels} mask={mask:#x}"
        );
    }
}
