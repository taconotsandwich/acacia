use acacia_audio_core::memory::AudioMemoryInternal;
use std::sync::{Arc, Mutex};

use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use acacia_audio_mixer::input::timestamp::CaptureTimestamp;
use acacia_audio_mixer::pcm::AudioPcmFormat;

use super::convert::CaptureAdapter;

pub(crate) type Input = Arc<Mutex<Box<dyn FnMut(&[f32], CaptureTimestamp) + Send>>>;
test_access! {

pub(crate) struct Destination<'a> {
    pub(crate) format: AudioPcmFormat,
    pub(crate) source_channel: Option<u16>,
    pub(crate) callback: &'a Input,
    pub(crate) memory: &'a AudioMemory,
}
}

test_access! {

pub(crate) struct Sink {
#[cfg(feature="test-support")]
    pub callback: Input,
#[cfg(not(feature="test-support"))]
    pub(crate) callback: Input,
#[cfg(feature="test-support")]
    pub adapter: CaptureAdapter,
#[cfg(not(feature="test-support"))]
    pub(crate) adapter: CaptureAdapter,
}
}
test_access! {

pub(crate) struct CaptureBuffers {
#[cfg(feature="test-support")]
    pub samples: Vec<f32>,
#[cfg(not(feature="test-support"))]
    pub(crate) samples: Vec<f32>,
#[cfg(feature="test-support")]
    pub sinks: Vec<Sink>,
#[cfg(not(feature="test-support"))]
    pub(crate) sinks: Vec<Sink>,
    _reservation: MemoryReservation,
}
}

impl CaptureBuffers {
    test_access! {
        pub(crate) fn new<'a>(
            frames: u32,
            source: AudioPcmFormat,
            destinations: impl ExactSizeIterator<Item = Destination<'a>>,
            context_bytes: usize,
        ) -> Result<Self, AudioError> {
            let count = destinations.len();
            let bytes = u128::from(frames) * u128::from(source.channels) * size_of::<f32>() as u128
                + count as u128 * size_of::<Sink>() as u128
                + context_bytes as u128;
            if frames == 0
                || frames > 65_536
                || source.sample_rate == 0
                || !(1..=64).contains(&source.channels)
                || count == 0
                || bytes > isize::MAX as u128
            {
                return Err(AudioError::InvalidParameter {
                    name: "shared capture storage",
                    reason: "invalid format, slice capacity or destination count",
                });
            }
            let mut destinations = destinations.peekable();
            // The first active input owns the shared unit's PCM, sink slots and
            // callback context until that unit is disposed. Rebuilds choose an owner
            // again; each destination pays for its own format conversion separately.
            let reservation = destinations
                .peek()
                .unwrap()
                .memory
                .reserve(AudioMemoryCategory::Streams, bytes as u64)?;
            let mut sinks = Vec::with_capacity(count);
            for destination in destinations {
                // Apple's std mutex initializes its pthread storage on first use.
                // Prepare that storage here, before the first native callback.
                drop(destination.callback.try_lock());
                sinks.push(Sink {
                    callback: destination.callback.clone(),
                    adapter: CaptureAdapter::new(
                        source,
                        destination.format,
                        destination.source_channel,
                        Some(destination.memory),
                    )?,
                });
            }
            Ok(Self {
                samples: vec![0.0; frames as usize * usize::from(source.channels)],
                sinks,
                _reservation: reservation,
            })
        }
    }
}

#[cfg(test)]
#[path = "../../tests/input/shared_storage.rs"]
pub(crate) mod tests;
