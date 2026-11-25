use super::*;
#[cfg(feature = "wav")]
use acacia_audio_codec::StreamSourceInternal;
use acacia_audio_codec::stream::{
    buffered, decoder::storage::PreparedDecoder, source::StreamSource,
};
use acacia_audio_core::AudioClipMetadataInternal;
#[cfg(feature = "wav")]
use acacia_audio_core::WavMetadataInternal;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioClipLoadType, AudioCodec};
use acacia_core::AssetId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioBankLoadOptions {
    pub codec: AudioCodec,
    pub load_type: AudioClipLoadType,
    /// Upper bound for buffered decoding. Required even when a container
    /// advertises a frame count. For streams without a declared length, this
    /// bounds the scan used to determine duration without retaining PCM.
    pub max_frames: u64,
}

impl<H: ControlHost> AudioBanks<H> {
    /// Decode synchronously on the calling control thread using the existing
    /// codec implementations. The reservation covers decode staging and both
    /// PCM allocations during conversion into shared storage. Errors leave the
    /// bank entry absent. Byte-backed streams retain their encoded allocation;
    /// file-backed streams keep only their path and format metadata.
    pub fn load_clip(
        &self,
        id: AudioBankId,
        name: &str,
        source: StreamSource,
        options: AudioBankLoadOptions,
    ) -> Result<(), AudioError> {
        self.lock().load_clip(id, name, source, options, None)
    }

    /// Copy encoded input only after checking room for the copy, then perform
    /// the same bounded load. Useful for borrowed network or managed bytes.
    pub fn load_clip_bytes(
        &self,
        id: AudioBankId,
        name: &str,
        bytes: &[u8],
        options: AudioBankLoadOptions,
    ) -> Result<(), AudioError> {
        validate_name(name)?;
        let mut registry = self.lock();
        registry.bank(id)?.can_insert(name)?;
        let initial = registry.memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Samples,
            bytes.len() as u64,
        )?;
        registry.load_clip(
            id,
            name,
            StreamSource::Bytes(Arc::from(bytes)),
            options,
            Some(initial),
        )
    }
}

impl<H: ControlHost> Registry<H> {
    fn load_clip(
        &mut self,
        id: AudioBankId,
        name: &str,
        source: StreamSource,
        options: AudioBankLoadOptions,
        initial: Option<acacia_audio_core::memory::MemoryReservation>,
    ) -> Result<(), AudioError> {
        validate_name(name)?;
        let registry = self;
        registry.bank(id)?.can_insert(name)?;
        if options.load_type == AudioClipLoadType::Buffer && options.max_frames == 0 {
            return Err(invalid(
                "buffered bank loads require a positive frame bound",
            ));
        }
        let mut decoder =
            PreparedDecoder::new(options.codec, source.clone(), None, Some(&registry.memory))?
                .open(acacia_audio_codec::stream::buffers::default_read_chunk_bytes())?;
        let rate = decoder.sample_rate();
        let channels = decoder.channels();
        if rate == 0
            || channels == 0
            || usize::from(channels) > acacia_audio_core::MAX_AUDIO_CHANNELS
        {
            return Err(AudioError::InvalidClipMetadata);
        }
        let frames = decoder.total_frames();
        let source_clip = AudioClip {
            metadata: acacia_audio_core::AudioClipMetadata::prepared_default(&registry.memory)?,
            load_type: AudioClipLoadType::Streaming,
            data: match &source {
                StreamSource::Path(path) => acacia_audio_core::AudioClipData::Streaming {
                    path: path.clone(),
                    codec: options.codec,
                    encoded: None,
                },
                StreamSource::Bytes(bytes) => acacia_audio_core::AudioClipData::Streaming {
                    path: std::path::Path::new("").into(),
                    codec: options.codec,
                    encoded: Some(Arc::clone(bytes)),
                },
            },
            sample_rate: rate,
            channels,
            frames: frames.unwrap_or(0),
            duration: frames.unwrap_or(0) as f64 / f64::from(rate),
        };
        let bound = match options.load_type {
            AudioClipLoadType::Streaming => {
                if frames.is_none() && options.max_frames == 0 {
                    return Err(invalid(
                        "unknown stream length requires a positive scan bound",
                    ));
                }
                None
            }
            AudioClipLoadType::Buffer => {
                if frames.is_some_and(|frames| frames > options.max_frames) {
                    return Err(invalid("audio exceeds the bank clip frame bound"));
                }
                Some(frames.unwrap_or(options.max_frames))
            }
        };
        let scan = frames.is_none() && options.load_type == AudioClipLoadType::Streaming;
        let working = bound
            .map(|bound| buffered::working_bytes(bound, channels))
            .transpose()?
            .unwrap_or(if scan {
                buffered::DECODE_CHUNK_FRAMES as u64 * u64::from(channels) * 4
            } else {
                0
            })
            .checked_add(registry.memory.untracked_bytes(&source_clip))
            .ok_or_else(|| invalid("bank load reservation overflows"))?;
        #[cfg(feature = "wav")]
        let memory = registry.memory.clone();
        let clip = registry.memory.allocate_clip(working, initial, move || {
            let clip = if let Some(bound) = bound {
                buffered::decode_buffered(&mut *decoder, Some(bound), source_clip.metadata)?
            } else {
                let mut clip = source_clip;
                if scan {
                    clip.frames = buffered::scan_frames(&mut *decoder, options.max_frames)?;
                    clip.duration = clip.frames as f64 / f64::from(rate);
                }
                clip
            };
            drop(decoder);
            #[cfg(feature = "wav")]
            let clip = {
                let mut clip = clip;
                if options.codec == AudioCodec::Wav {
                    let bytes = source.reader_storage_bytes(true)
                        + acacia_audio_codec::stream::source::ReadLimit::storage_bytes();
                    let _reader_memory = memory.reserve(
                        acacia_audio_core::AudioMemoryCategory::Streams,
                        bytes as u64,
                    )?;
                    clip.metadata = acacia_audio_core::AudioClipMetadata::from_wav_reader(
                        &mut source.open()?,
                        clip.frames,
                        &memory,
                    )?;
                }
                clip
            };
            acacia_audio_core::validate_clip(&clip, rate)?;
            Ok(clip)
        })?;
        registry.insert_asset(
            id,
            name,
            AudioBankAsset::Clip(AssetId::new(), Arc::new(clip)),
        )
    }
}
