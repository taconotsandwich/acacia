use acacia_audio_codec::StreamBufferOptionsInternal;
use acacia_audio_core::AudioClipMetadataInternal;
use acacia_audio_core::memory::AudioMemoryInternal;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use super::worker::StreamDriver;
use super::worker::StreamOpen;
use acacia_audio_codec::stream::decoder::storage::PreparedDecoder;
use acacia_audio_codec::stream::source::StreamSource;

use acacia_audio_codec::stream::buffers::StreamBufferOptions;
use acacia_audio_core::{AudioClip, AudioClipData, AudioCodec, AudioError};
test_access! {

/// One render-thread writer requests restarts; the worker publishes a matching
/// acknowledgement only after seeking and flushing. Old replies never expose
/// an earlier playback's PCM to the current request.
#[derive(Debug)]
pub(crate) struct RestartSignal {
    requested: AtomicU64,
    published: AtomicU64,
    generation: AtomicU64,
    _storage: acacia_audio_core::memory::MemoryReservation,
}
}

impl RestartSignal {
    test_access! {
        pub(crate) fn new(memory: &acacia_audio_core::AudioMemory) -> Result<Arc<Self>, AudioError> {
            let storage = memory.reserve(
                acacia_audio_core::AudioMemoryCategory::Streams,
                acacia_audio_core::memory::arc_storage_bytes::<Self>() as u64,
            )?;
            Ok(Arc::new(Self {
                requested: AtomicU64::new(0),
                published: AtomicU64::new(0),
                generation: AtomicU64::new(0),
                _storage: storage,
            }))
        }
    }

    test_access! {

        pub(crate) fn request(&self) -> u64 {
            self.requested
                .fetch_add(1, Ordering::AcqRel)
                .wrapping_add(1)
        }
    }

    test_access! {
        pub(crate) fn requested(&self) -> u64 {
            self.requested.load(Ordering::Acquire)
        }
    }

    test_access! {
        pub(crate) fn publish(&self, request: u64, generation: u64) {
            self.generation.store(generation, Ordering::Relaxed);
            self.published.store(request, Ordering::Release);
        }
    }

    pub(crate) fn generation(&self, request: u64) -> Option<u64> {
        if self.published.load(Ordering::Acquire) != request {
            return None;
        }
        let generation = self.generation.load(Ordering::Acquire);
        (self.published.load(Ordering::Acquire) == request).then_some(generation)
    }
}

#[derive(Clone, Copy)]
pub struct GraphStreamContext<'a> {
    pub driver: &'a StreamDriver,
    pub memory: &'a acacia_audio_core::AudioMemory,
    pub buffers: StreamBufferOptions,
}
test_access! {

pub(crate) enum GraphStream {
    Buffered(Arc<[f32]>),
    Streaming(crate::voice::stream::StreamingVoiceSource),
}
}

impl GraphStreamContext<'_> {
    test_access! {
        /// Predecode at most one ring's worth of source frames. Short assets fit
        /// entirely in this cache; long assets keep decoding on the normal worker.
        pub(crate) fn open(self, clip: &AudioClip, looping: bool) -> Result<GraphStream, AudioError> {
            self.buffers.validate()?;
            let AudioClipData::Streaming {
                path,
                codec,
                encoded,
            } = &clip.data
            else {
                unreachable!("stream clip")
            };
            let source = encoded.as_ref().map_or_else(
                || StreamSource::Path(path.clone()),
                |bytes| StreamSource::Bytes(Arc::clone(bytes)),
            );
            let frames = self.buffers.capacity_frames(clip.sample_rate)?;
            let prefix = decode_prefix(clip, *codec, &source, frames, self.buffers, self.memory)?;
            if prefix.ended {
                return Ok(GraphStream::Buffered(prefix.pcm));
            }
            let signal = RestartSignal::new(self.memory)?;
            let request = signal.request();
            let (consumer, _) = self.driver.open_restartable(
                StreamOpen {
                    memory: self.memory.clone(),
                    source,
                    codec: *codec,
                    source_rate: clip.sample_rate,
                    channels: clip.channels,
                    buffers: self.buffers,
                    start_frame: prefix.frames as u64,
                    looping,
                    loop_region: None,
                    total_frames: clip.frames,
                },
                Arc::clone(&signal),
            )?;
            let mut stream = consumer.claim();
            stream.set_restart_prefix(prefix.pcm, signal, request);
            Ok(GraphStream::Streaming(stream))
        }
    }
}
test_access! {

/// A streamed clip's first frames, decoded on the calling thread.
pub(super) struct DecodedPrefix {
    pub(super) pcm: Arc<[f32]>,
    pub(super) frames: usize,
    /// The source holds nothing past these frames.
    pub(super) ended: bool,
}
}

test_access! {

/// Decode at most `frames` from the start of `source`. The result is admitted
/// to `memory` until its PCM is dropped.
pub(super) fn decode_prefix(
    clip: &AudioClip,
    codec: AudioCodec,
    source: &StreamSource,
    frames: usize,
    buffers: StreamBufferOptions,
    memory: &acacia_audio_core::AudioMemory,
) -> Result<DecodedPrefix, AudioError> {
    let mut decoder = PreparedDecoder::new(
        codec,
        source.clone(),
        Some((clip.sample_rate, clip.channels)),
        Some(memory),
    )?
    .open(buffers.read_chunk_bytes)?;
    if decoder.sample_rate() != clip.sample_rate || decoder.channels() != clip.channels {
        return Err(AudioError::InvalidClipMetadata);
    }
    let channels = usize::from(clip.channels);
    let samples = acacia_audio_codec::stream::buffered::sample_capacity(frames as u64, clip.channels)?;
    let working = (samples as u64)
        .checked_mul(8)
        .ok_or(AudioError::InvalidClipMetadata)?;
    let mut read = 0;
    let mut ended = false;
    let metadata = acacia_audio_core::AudioClipMetadata::prepared_default(memory)?;
    let cached = memory.allocate_clip(working, None, || {
        let mut prefix = Vec::new();
        prefix
            .try_reserve_exact(samples)
            .map_err(|_| acacia_audio_core::error::decode_error("graph prefix allocation failed"))?;
        prefix.resize(samples, 0.0);
        while read < frames {
            let count = decoder.decode(&mut prefix[read * channels..], frames - read)?;
            if count == 0 {
                ended = true;
                break;
            }
            if count > frames - read {
                return Err(acacia_audio_core::error::decode_error(
                    "decoder exceeded graph prefix capacity",
                ));
            }
            read += count;
        }
        ended |= decoder.total_frames() == Some(read as u64);
        prefix.truncate(read * channels);
        for sample in &mut prefix {
            if !sample.is_finite() {
                *sample = 0.0;
            }
        }
        Ok(AudioClip {
            metadata,
            load_type: acacia_audio_core::AudioClipLoadType::Buffer,
            data: AudioClipData::Buffer(prefix.into()),
            sample_rate: clip.sample_rate,
            channels: clip.channels,
            frames: read as u64,
            duration: read as f64 / f64::from(clip.sample_rate),
        })
    })?;
    drop(decoder);
    let AudioClipData::Buffer(pcm) = cached.data else {
        unreachable!("decoded prefix")
    };
    Ok(DecodedPrefix {
        pcm,
        frames: read,
        ended,
    })
}
}

#[cfg(test)]
#[path = "../tests/stream/restart_memory.rs"]
mod memory_tests;
