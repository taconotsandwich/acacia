//! A streamed clip's first block, decoded ahead of any voice and kept resident,
//! so a voice starts on its first render instead of waiting for the decoder
//! thread to prebuffer.

use acacia_audio_codec::StreamBufferOptionsInternal;
use acacia_audio_core::memory::AudioMemoryInternal;
use std::fmt;
use std::sync::{Arc, Mutex, Weak};
use std::time::SystemTime;

use acacia_audio_codec::stream::buffers::threshold_frames;

use super::restart::decode_prefix;
use super::worker::StreamOpen;
use crate::voice::stream::StreamingVoiceProducer;
use acacia_audio_codec::stream::buffers::StreamBufferOptions;
use acacia_audio_codec::stream::source::StreamSource;
use acacia_audio_core::{AudioClip, AudioClipData, AudioCodec, AudioError, AudioMemory};

/// The blocks handles keep alive. A clip's source is all that reaches the stream
/// driver when a voice plays it, so a block is found by that source. Control
/// threads lock this while opening a stream; the audio thread never does.
static RESIDENT: Mutex<Vec<Weak<ResidentBlock>>> = Mutex::new(Vec::new());

/// Which content of a file a block was decoded from. A clip keeps its path while
/// the file under it is rewritten, and the decoder reads whatever is there, so a
/// block serves only the file it came from: a rewrite changes the length or the
/// modification time, and a file put in its place, on Unix, the identity too. A
/// rewrite within the file system's timestamp resolution that keeps the length
/// cannot be told apart. Bytes held in memory have nothing to tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileStamp {
    length: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    identity: (u64, u64),
}

impl FileStamp {
    /// The stamp of the file a source reads now. `None` for bytes, and for a file
    /// that cannot be read, which no block stands for.
    fn of(source: &StreamSource) -> Option<Self> {
        let StreamSource::Path(path) = source else {
            return None;
        };
        let metadata = std::fs::metadata(path).ok()?;
        Some(Self {
            length: metadata.len(),
            modified: metadata.modified().ok(),
            #[cfg(unix)]
            identity: {
                use std::os::unix::fs::MetadataExt;
                (metadata.dev(), metadata.ino())
            },
        })
    }
}

struct ResidentBlock {
    /// Holding the source keeps its allocation, and so its identity, unique.
    source: StreamSource,
    /// Taken before decoding, so a rewrite during it leaves a stamp that no
    /// longer matches rather than new content under the old stamp.
    stamp: Option<FileStamp>,
    codec: AudioCodec,
    sample_rate: u32,
    channels: u16,
    memory: AudioMemory,
    pcm: Arc<[f32]>,
    frames: usize,
}

/// Keeps a streamed clip's first block decoded while it lives. Dropping it frees
/// the block; voices of the clip then wait on the decoder thread to prebuffer as
/// any other stream does. A reloaded clip is a new source and needs a new handle,
/// and so does a clip whose file was rewritten: its voices no longer take the
/// block, which holds what the file held before.
pub struct AudioStreamPrefetch {
    block: Arc<ResidentBlock>,
}

impl fmt::Debug for AudioStreamPrefetch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AudioStreamPrefetch")
            .field("frames", &self.block.frames)
            .finish_non_exhaustive()
    }
}

impl AudioStreamPrefetch {
    /// How many frames of the clip stay resident.
    pub fn frames(&self) -> u64 {
        self.block.frames as u64
    }
}

struct Key<'a> {
    source: &'a StreamSource,
    codec: AudioCodec,
    sample_rate: u32,
    channels: u16,
    memory: &'a AudioMemory,
}

impl Key<'_> {
    /// The block of this source decoded from the file content `stamp` names. The
    /// stamp is asked for only when the source has a block, and outside the lock.
    fn resident(&self, stamp: impl FnOnce() -> Option<FileStamp>) -> Option<Arc<ResidentBlock>> {
        let candidates: Vec<_> = {
            let mut resident = RESIDENT.lock().expect("audio stream prefetch");
            resident.retain(|block| block.strong_count() > 0);
            resident
                .iter()
                .filter_map(Weak::upgrade)
                .filter(|block| self.matches(block))
                .collect()
        };
        if candidates.is_empty() {
            return None;
        }
        let stamp = stamp();
        candidates.into_iter().find(|block| block.stamp == stamp)
    }

    fn matches(&self, block: &ResidentBlock) -> bool {
        let same_source = match (self.source, &block.source) {
            (StreamSource::Bytes(a), StreamSource::Bytes(b)) => Arc::ptr_eq(a, b),
            (StreamSource::Path(a), StreamSource::Path(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        same_source
            && self.codec == block.codec
            && self.sample_rate == block.sample_rate
            && self.channels == block.channels
            && self.memory.is_same(&block.memory)
    }
}
test_access! {

/// Copy the clip's resident block, if it has one, into a new stream's ring and
/// mark it ready to play. Returns the frame its decoder starts from.
pub(super) fn fill(open: &StreamOpen, producer: &mut StreamingVoiceProducer) -> u64 {
    // A block starts at the clip's first frame. A graph's restartable stream
    // starts past its own prefix, so it stops here too.
    if open.start_frame != 0 {
        return open.start_frame;
    }
    let key = Key {
        source: &open.source,
        codec: open.codec,
        sample_rate: open.source_rate,
        channels: open.channels,
        memory: &open.memory,
    };
    let Some(block) = key.resident(|| FileStamp::of(&open.source)) else {
        return 0;
    };
    // A loop's end belongs to the decoder, which wraps there.
    let frames = open.loop_region.as_ref().map_or(block.frames, |region| {
        (block.frames as u64).min(region.end.saturating_sub(1)) as usize
    });
    let written = producer.write_interleaved(&block.pcm[..frames * usize::from(open.channels)]);
    if written > 0 {
        producer.prime();
    }
    written as u64
}
}

pub trait AudioStreamPrefetchInternal: Sized {
    fn new(
        clip: &AudioClip,
        buffers: StreamBufferOptions,
        memory: &AudioMemory,
    ) -> Result<Self, AudioError>;
}

impl AudioStreamPrefetchInternal for AudioStreamPrefetch {
    fn new(
        clip: &AudioClip,
        buffers: StreamBufferOptions,
        memory: &AudioMemory,
    ) -> Result<Self, AudioError> {
        buffers.validate()?;
        let AudioClipData::Streaming {
            path,
            codec,
            encoded,
        } = &clip.data
        else {
            return Err(AudioError::InvalidParameter {
                name: "clip",
                reason: "only a streaming clip has a block to prefetch",
            });
        };
        let source = encoded.as_ref().map_or_else(
            || StreamSource::Path(path.clone()),
            |bytes| StreamSource::Bytes(Arc::clone(bytes)),
        );
        let key = Key {
            source: &source,
            codec: *codec,
            sample_rate: clip.sample_rate,
            channels: clip.channels,
            memory,
        };
        let stamp = FileStamp::of(&source);
        if let Some(block) = key.resident(|| stamp) {
            return Ok(Self { block });
        }
        // As much as a stream would wait for, and never the whole clip: the
        // decoder has to reach the end itself to end or loop the voice.
        let capacity = buffers.capacity_frames(clip.sample_rate)?;
        let frames = threshold_frames(capacity, buffers.prebuffer_percent)
            .max(buffers.decode_frames as usize)
            .min(capacity)
            .min(usize::try_from(clip.frames.saturating_sub(1)).unwrap_or(usize::MAX));
        let prefix = decode_prefix(clip, *codec, &source, frames, buffers, memory)?;
        let block = Arc::new(ResidentBlock {
            frames: prefix.frames - usize::from(prefix.ended && prefix.frames > 0),
            pcm: prefix.pcm,
            source,
            stamp,
            codec: *codec,
            sample_rate: clip.sample_rate,
            channels: clip.channels,
            memory: memory.clone(),
        });
        RESIDENT
            .lock()
            .expect("audio stream prefetch")
            .push(Arc::downgrade(&block));
        Ok(Self { block })
    }
}
