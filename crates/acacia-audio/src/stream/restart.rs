use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use super::{
    decoder::open_decoder,
    source::StreamSource,
    worker::{StreamDriver, StreamOpen},
};
use crate::{AudioClip, AudioClipData, AudioError, StreamBufferOptions};

/// One render-thread writer requests restarts; the worker publishes a matching
/// acknowledgement only after seeking and flushing. Old replies never expose
/// an earlier playback's PCM to the current request.
#[derive(Debug, Default)]
pub(crate) struct RestartSignal {
    requested: AtomicU64,
    published: AtomicU64,
    generation: AtomicU64,
}

impl RestartSignal {
    pub(crate) fn request(&self) -> u64 {
        self.requested
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1)
    }
    pub(crate) fn requested(&self) -> u64 {
        self.requested.load(Ordering::Acquire)
    }
    pub(crate) fn publish(&self, request: u64, generation: u64) {
        self.generation.store(generation, Ordering::Relaxed);
        self.published.store(request, Ordering::Release);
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
pub(crate) struct GraphStreamContext<'a> {
    pub driver: &'a StreamDriver,
    pub buffers: StreamBufferOptions,
}

pub(crate) enum GraphStream {
    Buffered(Arc<[f32]>),
    Streaming(crate::voice::stream::StreamingVoiceSource),
}

impl GraphStreamContext<'_> {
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
        let mut decoder = open_decoder(*codec, source.clone())?;
        if decoder.sample_rate() != clip.sample_rate || decoder.channels() != clip.channels {
            return Err(AudioError::InvalidClipMetadata);
        }
        let frames =
            (u64::from(clip.sample_rate) * u64::from(self.buffers.ring_ms)).div_ceil(1000) as usize;
        let channels = usize::from(clip.channels);
        let mut prefix = vec![0.0; frames * channels];
        let mut read = 0;
        let mut ended = false;
        while read < frames {
            let count = decoder.decode(&mut prefix[read * channels..], frames - read)?;
            if count == 0 {
                ended = true;
                break;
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
        let prefix: Arc<[f32]> = prefix.into();
        if ended {
            return Ok(GraphStream::Buffered(prefix));
        }
        let signal = Arc::new(RestartSignal::default());
        let request = signal.request();
        let (consumer, _) = self.driver.open_restartable(
            StreamOpen {
                source,
                codec: *codec,
                source_rate: clip.sample_rate,
                output_rate: clip.sample_rate,
                channels: clip.channels,
                latency_ms: self.buffers.ring_ms,
                decode_frames: self.buffers.decode_frames,
                start_frame: read as u64,
                looping,
                loop_region: None,
                total_frames: clip.frames,
            },
            Arc::clone(&signal),
        )?;
        let mut stream = consumer.claim();
        stream.set_restart_prefix(prefix, signal, request);
        Ok(GraphStream::Streaming(stream))
    }
}

#[cfg(all(test, feature = "wav", not(target_arch = "wasm32")))]
#[path = "../tests/stream/restart.rs"]
mod tests;
