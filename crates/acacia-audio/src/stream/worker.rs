use std::sync::atomic::AtomicUsize;
use std::sync::Arc;

use crossbeam_channel::{Receiver, Sender};

use crate::mixer::diagnostics::AudioDiagnostics;
use crate::mixer::reclaim::{drain_reclaims, ReclaimReceiver};
use crate::voice::stream::{streaming_voice_with_latency, StreamingVoiceConsumer};
use crate::{AudioCodec, AudioError};

use super::decoder::codec_enabled;
use super::set::{StreamPermit, StreamRequest, StreamSet, DECODE_FRAMES};
use super::source::StreamSource;

pub(crate) struct StreamDriver {
    sender: Sender<StreamRequest>,
    count: Arc<AtomicUsize>,
    capacity: usize,
    #[cfg(target_arch = "wasm32")]
    web: std::sync::Mutex<WebDriver>,
}

#[cfg(target_arch = "wasm32")]
struct WebDriver {
    receiver: Receiver<StreamRequest>,
    set: StreamSet,
    reclaim_rx: ReclaimReceiver,
}

impl StreamDriver {
    pub(crate) fn new(
        capacity: usize,
        diagnostics: AudioDiagnostics,
        reclaim_rx: ReclaimReceiver,
    ) -> Result<Self, AudioError> {
        let capacity = capacity.clamp(1, 256);
        let (sender, receiver) = crossbeam_channel::bounded(capacity);
        let set = StreamSet::new(capacity, diagnostics);
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::Builder::new()
            .name("acacia-audio-stream".into())
            .spawn(move || {
                run(set, receiver, reclaim_rx, capacity);
            })?;
        Ok(Self {
            sender,
            count: Arc::new(AtomicUsize::new(0)),
            capacity,
            #[cfg(target_arch = "wasm32")]
            web: std::sync::Mutex::new(WebDriver {
                receiver,
                set,
                reclaim_rx,
            }),
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn open(
        &self,
        source: StreamSource,
        codec: AudioCodec,
        source_rate: u32,
        output_rate: u32,
        channels: u16,
        latency_ms: u32,
        start_frame: u64,
        looping: bool,
        loop_region: Option<std::ops::Range<u64>>,
        total_frames: u64,
    ) -> Result<(StreamingVoiceConsumer, Option<StreamingVoiceConsumer>), AudioError> {
        if !codec_enabled(codec) {
            return Err(AudioError::UnsupportedFormat(format!(
                "{codec:?} decoder is disabled"
            )));
        }
        let permit = StreamPermit::acquire(&self.count, self.capacity)?;
        let output_rate = if loop_region.is_some() {
            source_rate
        } else {
            output_rate
        };
        let (producer, consumer) = streaming_voice_with_latency(output_rate, channels, latency_ms)
            .ok_or(AudioError::InvalidClipMetadata)?;
        let (release, release_consumer) = if loop_region
            .as_ref()
            .is_some_and(|region| region.end < total_frames)
        {
            let (producer, consumer) =
                streaming_voice_with_latency(output_rate, channels, latency_ms)
                    .ok_or(AudioError::InvalidClipMetadata)?;
            (Some(producer), Some(consumer))
        } else {
            (None, None)
        };
        self.sender
            .try_send(StreamRequest {
                source,
                codec,
                source_rate,
                start_frame,
                looping,
                loop_region,
                release,
                producer,
                permit,
            })
            .map_err(|_| AudioError::CommandQueueFull)?;
        Ok((consumer, release_consumer))
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pump(&self) {
        let mut web = self
            .web
            .lock()
            .expect("web stream pump is game-thread owned");
        while let Ok(request) = web.receiver.try_recv() {
            web.set.open(request);
        }
        drain_reclaims(&web.reclaim_rx);
        web.set.pump(self.capacity * DECODE_FRAMES);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "../tests/stream/worker.rs"]
mod tests;

#[cfg(not(target_arch = "wasm32"))]
fn run(
    mut set: StreamSet,
    receiver: Receiver<StreamRequest>,
    reclaim_rx: ReclaimReceiver,
    capacity: usize,
) {
    use crossbeam_channel::{RecvTimeoutError, TryRecvError};
    use std::time::Duration;
    let mut closing = false;
    let mut refilled = false;
    loop {
        if !closing {
            // Keep filling while decoders make progress. A fixed wait after
            // every 1024-frame refill cannot sustain many high-pitch streams.
            let request = if refilled {
                receiver.try_recv().map_err(|error| match error {
                    TryRecvError::Empty => RecvTimeoutError::Timeout,
                    TryRecvError::Disconnected => RecvTimeoutError::Disconnected,
                })
            } else {
                receiver.recv_timeout(Duration::from_millis(2))
            };
            match request {
                Ok(request) => set.open(request),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    closing = true;
                    set.finish_all();
                }
            }
            while let Ok(request) = receiver.try_recv() {
                set.open(request);
            }
        }
        drain_reclaims(&reclaim_rx);
        refilled = set.pump(capacity * DECODE_FRAMES) > 0;
        if closing {
            if set.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}
