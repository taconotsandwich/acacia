use crate::*;
use acacia_audio_codec::stream::decoder::AudioDecoder;
use acacia_audio_codec::stream::source::StreamSource;
use acacia_audio_core::AudioClipMetadataInternal;
use acacia_audio_core::{
    AudioError, AudioMemoryCategory, clip::AudioClip, clip::AudioClipData, clip::AudioClipLoadType, clip::AudioCodec,
};
use std::sync::Arc;

type AudioBanks = crate::AudioBanks<acacia_audio_source_graph::MixerHost>;

fn wave() -> Arc<[u8]> {
    let mut bytes = b"RIFF".to_vec();
    bytes.extend(0u32.to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(48_000u32.to_le_bytes());
    bytes.extend(96_000u32.to_le_bytes());
    bytes.extend(2u16.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(8u32.to_le_bytes());
    for sample in [8192i16, -8192, 16384, 0] {
        bytes.extend(sample.to_le_bytes());
    }
    bytes.extend(b"cue ");
    bytes.extend(28u32.to_le_bytes());
    for value in [1u32, 9, 0, u32::from_le_bytes(*b"data"), 0, 0, 2] {
        bytes.extend(value.to_le_bytes());
    }
    let length = (bytes.len() - 8) as u32;
    bytes[4..8].copy_from_slice(&length.to_le_bytes());
    bytes.into()
}

#[test]
fn bank_loading_reserves_decode_peak_before_allocating_and_preserves_metadata() {
    let banks = AudioBanks::default();
    let id = banks.create("decoded").unwrap();
    let bytes = wave();
    let working = acacia_audio_codec::stream::buffered::working_bytes(4, 1).unwrap() + bytes.len() as u64;
    let options = AudioBankLoadOptions {
        codec: AudioCodec::Wav,
        load_type: AudioClipLoadType::Buffer,
        max_frames: 4,
    };
    banks
        .memory()
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Samples), working - 1)
        .unwrap();
    assert!(matches!(
        banks.load_clip(id, "tone", StreamSource::Bytes(bytes.clone()), options),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert!(banks.asset_names(id).unwrap().is_empty());
    assert_eq!(banks.memory().samples().resident_bytes(), 0);
    banks
        .memory()
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Samples), working)
        .unwrap();
    banks
        .load_clip(id, "tone", StreamSource::Bytes(bytes.clone()), options)
        .unwrap();
    let clip = banks.asset::<AudioClip>(id, "tone").unwrap().get().unwrap();
    assert_eq!(clip.frames, 4);
    let AudioClipData::Buffer(samples) = acacia_audio_core::engine::clip_data(&clip) else {
        panic!("buffered clip expected");
    };
    assert_eq!(&**samples, &[0.25, -0.25, 0.5, 0.0]);
    assert_eq!((clip.cues()[0].id, clip.cues()[0].frame), (9, 2));
    let memory = banks.memory().samples();
    assert_eq!(memory.pcm_bytes, 16);
    assert_eq!(memory.encoded_bytes, 0);
    assert_eq!(memory.peak_bytes, working);
    banks.remove_asset(id, "tone").unwrap();
    assert_eq!(banks.memory().samples().resident_bytes(), 16);
    drop(clip);
    assert_eq!(banks.memory().samples().resident_bytes(), 0);
}

#[test]
fn bank_loading_rejects_bad_bounds_and_corruption_without_retaining_input() {
    let banks = AudioBanks::default();
    let id = banks.create("invalid").unwrap();
    let bytes = wave();
    for max_frames in [0, 3] {
        assert!(
            banks
                .load_clip(
                    id,
                    "bad",
                    StreamSource::Bytes(bytes.clone()),
                    AudioBankLoadOptions {
                        codec: AudioCodec::Wav,
                        load_type: AudioClipLoadType::Buffer,
                        max_frames,
                    }
                )
                .is_err()
        );
    }
    let mut corrupted = bytes.to_vec();
    let last = corrupted.len() - 4;
    corrupted[last..].copy_from_slice(&4u32.to_le_bytes());
    let corrupted: Arc<[u8]> = corrupted.into();
    assert!(
        banks
            .load_clip(
                id,
                "bad",
                StreamSource::Bytes(corrupted.clone()),
                AudioBankLoadOptions {
                    codec: AudioCodec::Wav,
                    load_type: AudioClipLoadType::Buffer,
                    max_frames: 4,
                }
            )
            .is_err()
    );
    assert!(banks.asset_names(id).unwrap().is_empty());
    assert_eq!(banks.memory().samples().resident_bytes(), 0);
}

#[test]
fn bank_loading_streams_reuse_encoded_storage_and_disk_streams_need_no_sample_budget() {
    let banks = AudioBanks::default();
    let id = banks.create("streamed").unwrap();
    let bytes = wave();
    let options = AudioBankLoadOptions {
        codec: AudioCodec::Wav,
        load_type: AudioClipLoadType::Streaming,
        max_frames: 0,
    };
    banks
        .memory()
        .set_limit(
            Some(acacia_audio_core::AudioMemoryCategory::Samples),
            bytes.len() as u64,
        )
        .unwrap();
    for name in ["a", "b"] {
        banks
            .load_clip(id, name, StreamSource::Bytes(bytes.clone()), options)
            .unwrap();
    }
    assert_eq!(banks.memory().samples().encoded_bytes, bytes.len() as u64);
    let clip = banks.asset::<AudioClip>(id, "a").unwrap().get().unwrap();
    let AudioClipData::Streaming {
        encoded: Some(encoded), ..
    } = acacia_audio_core::engine::clip_data(&clip)
    else {
        panic!("encoded stream expected");
    };
    assert!(Arc::ptr_eq(encoded, &bytes));
    assert_eq!(clip.cues()[0].frame, 2);

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("stream.wav");
    std::fs::write(&path, &bytes).unwrap();
    let disk = AudioBanks::default();
    let id = disk.create("disk").unwrap();
    disk.memory()
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Samples), 0)
        .unwrap();
    disk.load_clip(id, "tone", StreamSource::Path(path.into()), options)
        .unwrap();
    assert_eq!(disk.memory().samples().resident_bytes(), 0);
    let clip = disk.asset::<AudioClip>(id, "tone").unwrap().get().unwrap();
    assert_eq!(clip.frames, 4);
    assert_eq!(clip.cues()[0].frame, 2);
}

struct UnreliableDecoder {
    remaining: usize,
}
impl AudioDecoder for UnreliableDecoder {
    fn sample_rate(&self) -> u32 {
        48_000
    }
    fn channels(&self) -> u16 {
        1
    }
    fn total_frames(&self) -> Option<u64> {
        Some(2)
    }
    fn seek(&mut self, _: u64) -> Result<u64, AudioError> {
        Ok(0)
    }
    fn decode(&mut self, out: &mut [f32], max: usize) -> Result<usize, AudioError> {
        let count = self.remaining.min(max).min(out.len());
        out[..count].fill(1.0);
        self.remaining -= count;
        Ok(count)
    }
}

#[test]
fn bank_loading_never_trusts_advertised_length_to_allow_buffer_growth() {
    let mut decoder = UnreliableDecoder { remaining: 8 };
    let error =
        acacia_audio_codec::stream::buffered::decode_buffered(&mut decoder, Some(2), Default::default()).unwrap_err();
    assert!(error.to_string().contains("frame reservation"));
}

#[test]
fn bank_loading_supports_each_enabled_codec_for_buffered_and_streamed_residency() {
    #[allow(unused_mut)]
    let mut sources: Vec<(AudioCodec, Arc<[u8]>)> = vec![(AudioCodec::Wav, wave())];
    #[cfg(feature = "qoa")]
    {
        let mut bytes = b"qoaf".to_vec();
        bytes.extend(20u32.to_be_bytes());
        bytes.push(1);
        bytes.extend(&48_000u32.to_be_bytes()[1..]);
        bytes.extend(20u16.to_be_bytes());
        bytes.extend(32u16.to_be_bytes());
        bytes.resize(40, 0);
        sources.push((AudioCodec::Qoa, bytes.into()));
    }
    #[cfg(feature = "vorbis")]
    sources.push((
        AudioCodec::Vorbis,
        Arc::from(&include_bytes!("../../../acacia-audio-codec/src/tests/stream/fixtures/tone.ogg")[..]),
    ));
    #[cfg(feature = "opus")]
    sources.push((
        AudioCodec::Opus,
        Arc::from(&include_bytes!("../../../acacia-audio-codec/src/tests/stream/fixtures/tone.opus")[..]),
    ));
    #[cfg(feature = "flac")]
    sources.push((
        AudioCodec::Flac,
        Arc::from(&include_bytes!("../../../acacia-audio-codec/src/tests/stream/fixtures/tone.flac")[..]),
    ));
    #[cfg(feature = "mp3")]
    for bytes in [
        &include_bytes!("../../../acacia-audio-codec/src/tests/stream/fixtures/tone-cbr.mp3")[..],
        &include_bytes!("../../../acacia-audio-codec/src/tests/stream/fixtures/tone-vbr-id3.mp3")[..],
        &include_bytes!("../../../acacia-audio-codec/src/tests/stream/fixtures/tone-vbr-no-xing.mp3")[..],
    ] {
        sources.push((AudioCodec::Mp3, Arc::from(bytes)));
    }
    let banks = AudioBanks::default();
    let id = banks.create("codecs").unwrap();
    let bank_storage = banks.memory().usage(None).reserved_bytes;
    for (codec, bytes) in sources {
        for load_type in [AudioClipLoadType::Buffer, AudioClipLoadType::Streaming] {
            let category = Some(AudioMemoryCategory::Streams);
            if codec != AudioCodec::Wav {
                banks.memory().set_limit(category, 0).unwrap();
                assert!(matches!(
                    banks.load_clip(
                        id,
                        "clip",
                        StreamSource::Bytes(bytes.clone()),
                        AudioBankLoadOptions {
                            codec,
                            load_type,
                            max_frames: 1_048_576
                        }
                    ),
                    Err(AudioError::MemoryBudget { .. })
                ));
                assert!(banks.asset_names(id).unwrap().is_empty());
                assert_eq!(banks.memory().usage(None).reserved_bytes, bank_storage);
            }
            banks.memory().set_limit(category, u64::MAX).unwrap();
            banks
                .load_clip(
                    id,
                    "clip",
                    StreamSource::Bytes(bytes.clone()),
                    AudioBankLoadOptions {
                        codec,
                        load_type,
                        max_frames: 1_048_576,
                    },
                )
                .unwrap_or_else(|error| panic!("{codec:?} {load_type:?}: {error}"));
            let clip = banks.asset::<AudioClip>(id, "clip").unwrap().get().unwrap();
            assert!(clip.frames > 0);
            assert_eq!(clip.load_type, load_type);
            assert_eq!(banks.memory().usage(category).reserved_bytes, 0);
            banks.remove_asset(id, "clip").unwrap();
        }
    }
}

#[test]
fn bank_file_loading_reserves_readers_and_releases_them_before_metadata_scan() {
    let banks = AudioBanks::default();
    let id = banks.create("reader capacity").unwrap();
    let memory = banks.memory();
    let bank_storage = memory.usage(None).reserved_bytes;
    assert!(bank_storage > 0);
    let category = Some(AudioMemoryCategory::Streams);
    let options = AudioBankLoadOptions {
        codec: AudioCodec::Wav,
        load_type: AudioClipLoadType::Streaming,
        max_frames: 0,
    };
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("file.wav");
    let prepared = acacia_audio_codec::stream::decoder::storage::PreparedDecoder::new(
        options.codec,
        StreamSource::Path(path.clone().into()),
        None,
        Some(&memory),
    )
    .unwrap();
    let reader = memory.usage(category).reserved_bytes;
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, bank_storage);
    memory.set_limit(category, reader - 1).unwrap();
    assert!(matches!(
        banks.load_clip(id, "clip", StreamSource::Path(path.clone().into()), options),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, bank_storage);
    assert!(banks.asset_names(id).unwrap().is_empty());

    memory.set_limit(category, reader).unwrap();
    std::fs::write(&path, wave()).unwrap();
    banks
        .load_clip(id, "clip", StreamSource::Path(path.clone().into()), options)
        .unwrap();
    let clip = banks.asset::<AudioClip>(id, "clip").unwrap().get().unwrap();
    assert_eq!(clip.cues()[0].frame, 2);
    assert_eq!(memory.usage(category).peak_bytes, reader);
    assert_eq!(memory.usage(category).reserved_bytes, 0);
    let retained = memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes;
    assert!(retained > acacia_audio_core::engine::clip_metadata(&clip).storage_bytes().unwrap());
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    banks.remove_asset(id, "clip").unwrap();
    let external = memory.usage(None).reserved_bytes;
    assert!(external > bank_storage && external < retained);
    drop(clip);
    assert_eq!(memory.usage(None).reserved_bytes, bank_storage);

    let mut bytes = wave().to_vec();
    let last = bytes.len() - 4;
    bytes[last..].copy_from_slice(&4u32.to_le_bytes());
    std::fs::write(&path, bytes).unwrap();
    assert!(
        banks
            .load_clip(id, "bad", StreamSource::Path(path.into()), options)
            .is_err()
    );
    assert!(banks.asset_names(id).unwrap().is_empty());
    assert_eq!(memory.usage(None).reserved_bytes, bank_storage);
    banks.unload(id).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[cfg(feature = "mp3")]
#[test]
fn bank_loading_unknown_stream_length_requires_and_obeys_its_scan_bound() {
    let banks = AudioBanks::default();
    let id = banks.create("unknown length").unwrap();
    let bytes: Arc<[u8]> =
        Arc::from(&include_bytes!("../../../acacia-audio-codec/src/tests/stream/fixtures/tone-vbr-no-xing.mp3")[..]);
    let decoder = acacia_audio_codec::stream::decoder::storage::PreparedDecoder::new(
        AudioCodec::Mp3,
        StreamSource::Bytes(bytes.clone()),
        None,
        None,
    )
    .and_then(|prepared| prepared.open(acacia_audio_codec::stream::buffers::default_read_chunk_bytes()))
    .unwrap();
    assert_eq!(decoder.total_frames(), None);
    let scan_bytes = acacia_audio_codec::stream::buffered::DECODE_CHUNK_FRAMES as u64
        * u64::from(decoder.channels())
        * size_of::<f32>() as u64;
    drop(decoder);
    for max_frames in [0, 1] {
        assert!(
            banks
                .load_clip(
                    id,
                    "bounded",
                    StreamSource::Bytes(bytes.clone()),
                    AudioBankLoadOptions {
                        codec: AudioCodec::Mp3,
                        load_type: AudioClipLoadType::Streaming,
                        max_frames,
                    }
                )
                .is_err()
        );
        assert_eq!(banks.memory().samples().resident_bytes(), 0);
    }
    banks
        .load_clip(
            id,
            "bounded",
            StreamSource::Bytes(bytes.clone()),
            AudioBankLoadOptions {
                codec: AudioCodec::Mp3,
                load_type: AudioClipLoadType::Streaming,
                max_frames: 1_048_576,
            },
        )
        .unwrap();
    let value = banks.memory().samples();
    assert_eq!(value.pcm_bytes, 0);
    assert_eq!(value.encoded_bytes, bytes.len() as u64);
    assert_eq!(value.peak_bytes, scan_bytes + bytes.len() as u64);
    let clip = banks.asset::<AudioClip>(id, "bounded").unwrap().get().unwrap();
    assert!(clip.frames > 1);
    assert_eq!(clip.duration, clip.frames as f64 / f64::from(clip.sample_rate));
}

#[test]
fn bank_byte_loading_copies_its_input_and_a_refusal_keeps_nothing() {
    let bytes = wave();
    let options = AudioBankLoadOptions {
        codec: AudioCodec::Wav,
        load_type: AudioClipLoadType::Streaming,
        max_frames: 0,
    };
    let budget = AudioBanks::default();
    let id = budget.create("budget").unwrap();
    budget
        .memory()
        .set_limit(Some(AudioMemoryCategory::Samples), bytes.len() as u64 - 1)
        .unwrap();
    assert!(matches!(
        crate::engine::load_clip_bytes(&budget, id, "tone", &bytes, options),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert!(budget.asset_names(id).unwrap().is_empty());
    assert_eq!(budget.memory().samples().resident_bytes(), 0);

    let banks = AudioBanks::default();
    let id = banks.create("bytes").unwrap();
    assert!(crate::engine::load_clip_bytes(&banks, id, "", &bytes, options).is_err());
    assert!(crate::engine::load_clip_bytes(&banks, AudioBank::from_raw(0), "tone", &bytes, options).is_err());
    assert!(crate::engine::load_clip_bytes(&banks, id, "tone", b"noise", options).is_err());
    assert!(banks.asset_names(id).unwrap().is_empty());
    assert_eq!(banks.memory().samples().resident_bytes(), 0);

    crate::engine::load_clip_bytes(&banks, id, "tone", &bytes, options).unwrap();
    assert!(crate::engine::load_clip_bytes(&banks, id, "tone", &bytes, options).is_err());
    let clip = banks.asset::<AudioClip>(id, "tone").unwrap().get().unwrap();
    let AudioClipData::Streaming {
        encoded: Some(encoded), ..
    } = acacia_audio_core::engine::clip_data(&clip)
    else {
        panic!("byte-backed stream expected");
    };
    assert_eq!(&**encoded, &*bytes);
    assert!(!Arc::ptr_eq(encoded, &bytes));
    assert_eq!(clip.frames, 4);
    assert_eq!(clip.cues()[0].frame, 2);
    assert_eq!(banks.memory().samples().encoded_bytes, bytes.len() as u64);
    banks.remove_asset(id, "tone").unwrap();
    drop(clip);
    assert_eq!(banks.memory().samples().resident_bytes(), 0);
}

/// One silent 16-bit frame with `channels` channels.
fn silent_wave(channels: u16) -> Arc<[u8]> {
    let frame_bytes = channels * 2;
    let mut bytes = b"RIFF".to_vec();
    bytes.extend(0u32.to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(channels.to_le_bytes());
    bytes.extend(48_000u32.to_le_bytes());
    bytes.extend((48_000 * u32::from(frame_bytes)).to_le_bytes());
    bytes.extend(frame_bytes.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(u32::from(frame_bytes).to_le_bytes());
    bytes.resize(bytes.len() + usize::from(frame_bytes), 0);
    let length = (bytes.len() - 8) as u32;
    bytes[4..8].copy_from_slice(&length.to_le_bytes());
    bytes.into()
}

#[test]
fn bank_loading_accepts_the_widest_channel_count() {
    let banks = AudioBanks::default();
    let id = banks.create("wide").unwrap();
    let options = AudioBankLoadOptions {
        codec: AudioCodec::Wav,
        load_type: AudioClipLoadType::Buffer,
        max_frames: 1,
    };
    let widest = acacia_audio_core::MAX_AUDIO_CHANNELS as u16;
    banks
        .load_clip(id, "widest", StreamSource::Bytes(silent_wave(widest)), options)
        .unwrap();
    let clip = banks.asset::<AudioClip>(id, "widest").unwrap().get().unwrap();
    assert_eq!((clip.channels, clip.frames), (widest, 1));
    assert!(
        banks
            .load_clip(id, "wider", StreamSource::Bytes(silent_wave(widest + 1)), options)
            .is_err()
    );
    assert_eq!(banks.asset_names(id).unwrap(), ["widest"]);
}
