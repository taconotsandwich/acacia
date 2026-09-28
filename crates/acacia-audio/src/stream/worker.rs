use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crossbeam_channel::{Receiver, Sender};

use crate::mixer::diagnostics::AudioDiagnostics;
use crate::mixer::reclaim::{ReclaimReceiver, drain_reclaims};
use crate::voice::stream::{StreamingVoiceConsumer, streaming_voice_with_latency};
use crate::{AudioCodec, AudioError};

use super::decoder::codec_enabled;
use super::set::{StreamPermit, StreamRequest, StreamSet};
use super::source::StreamSource;

/// Everything a stream needs to start decoding a clip for one voice.
pub(crate) struct StreamOpen {
    pub(crate) source: StreamSource,
    pub(crate) codec: AudioCodec,
    pub(crate) source_rate: u32,
    pub(crate) output_rate: u32,
    pub(crate) channels: u16,
    pub(crate) latency_ms: u32,
    pub(crate) decode_frames: u32,
    pub(crate) start_frame: u64,
    pub(crate) looping: bool,
    pub(crate) loop_region: Option<std::ops::Range<u64>>,
    pub(crate) total_frames: u64,
}

pub(crate) struct StreamDriver {
    sender: Sender<StreamRequest>,
    count: Arc<AtomicUsize>,
    capacity: usize,
    stopped: Arc<AtomicBool>,
    #[cfg(not(target_arch = "wasm32"))]
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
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
        // A seek or loop change opens a replacement stream while the old one
        // still plays, so the set holds one extra stream per voice.
        let (sender, receiver) = crossbeam_channel::bounded(2 * capacity);
        let set = StreamSet::new(2 * capacity, diagnostics);
        let stopped = Arc::new(AtomicBool::new(false));
        #[cfg(not(target_arch = "wasm32"))]
        let closing = Arc::clone(&stopped);
        #[cfg(not(target_arch = "wasm32"))]
        let thread = std::thread::Builder::new()
            .name("acacia-audio-stream".into())
            .spawn(move || {
                run(set, receiver, reclaim_rx, closing);
            })?;
        Ok(Self {
            sender,
            count: Arc::new(AtomicUsize::new(0)),
            capacity,
            stopped,
            #[cfg(not(target_arch = "wasm32"))]
            thread: std::sync::Mutex::new(Some(thread)),
            #[cfg(target_arch = "wasm32")]
            web: std::sync::Mutex::new(WebDriver {
                receiver,
                set,
                reclaim_rx,
            }),
        })
    }

    /// Open a stream for a new voice. Fails with `NoVoiceSlot` once
    /// `capacity` streams are open.
    pub(crate) fn open(
        &self,
        open: StreamOpen,
    ) -> Result<(StreamingVoiceConsumer, Option<StreamingVoiceConsumer>), AudioError> {
        self.request(open, self.capacity, None)
    }

    /// Open a replacement stream for a voice that seeks or changes its loop.
    /// The old stream stays open until the mixer swaps, so replacements may
    /// use the extra slots beyond `capacity`.
    pub(crate) fn reopen(
        &self,
        open: StreamOpen,
    ) -> Result<(StreamingVoiceConsumer, Option<StreamingVoiceConsumer>), AudioError> {
        self.request(open, 2 * self.capacity, None)
    }

    pub(crate) fn open_restartable(
        &self,
        open: StreamOpen,
        restart: Arc<super::restart::RestartSignal>,
    ) -> Result<(StreamingVoiceConsumer, Option<StreamingVoiceConsumer>), AudioError> {
        self.request(open, self.capacity, Some(restart))
    }

    fn request(
        &self,
        open: StreamOpen,
        permit_cap: usize,
        restart: Option<Arc<super::restart::RestartSignal>>,
    ) -> Result<(StreamingVoiceConsumer, Option<StreamingVoiceConsumer>), AudioError> {
        if self.stopped.load(Ordering::Acquire) {
            return Err(AudioError::CommandQueueFull);
        }
        crate::StreamBufferOptions {
            ring_ms: open.latency_ms,
            decode_frames: open.decode_frames,
        }
        .validate()?;
        if !codec_enabled(open.codec) {
            return Err(AudioError::UnsupportedFormat(format!(
                "{:?} decoder is disabled",
                open.codec
            )));
        }
        let permit = StreamPermit::acquire(&self.count, permit_cap)?;
        let ring_rate = if restart.is_some() || open.loop_region.is_some() {
            open.source_rate
        } else {
            open.output_rate
        };
        let (producer, consumer) =
            streaming_voice_with_latency(ring_rate, open.channels, open.latency_ms)
                .ok_or(AudioError::InvalidClipMetadata)?;
        let (release, release_consumer) = if open
            .loop_region
            .as_ref()
            .is_some_and(|region| region.end < open.total_frames)
        {
            let (producer, consumer) =
                streaming_voice_with_latency(ring_rate, open.channels, open.latency_ms)
                    .ok_or(AudioError::InvalidClipMetadata)?;
            (Some(producer), Some(consumer))
        } else {
            (None, None)
        };
        self.sender
            .try_send(StreamRequest {
                restart,
                decode_frames: open.decode_frames as usize,
                source: open.source,
                codec: open.codec,
                source_rate: open.source_rate,
                start_frame: open.start_frame,
                looping: open.looping,
                loop_region: open.loop_region,
                release,
                producer,
                permit,
            })
            .map_err(|_| AudioError::CommandQueueFull)?;
        Ok((consumer, release_consumer))
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pump(&self) {
        if self.stopped.load(Ordering::Acquire) {
            return;
        }
        let mut web = self
            .web
            .lock()
            .expect("web stream pump is game-thread owned");
        while let Ok(request) = web.receiver.try_recv() {
            web.set.open(request);
        }
        drain_reclaims(&web.reclaim_rx);
        web.set.pump_round();
    }

    pub(crate) fn shutdown(&self) {
        self.stopped.store(true, Ordering::Release);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(thread) = self
            .thread
            .lock()
            .expect("audio stream worker shutdown")
            .take()
        {
            let _ = thread.join();
        }
        #[cfg(target_arch = "wasm32")]
        {
            let mut web = self.web.lock().expect("web stream pump shutdown");
            while web.receiver.try_recv().is_ok() {}
            web.set.clear();
            drain_reclaims(&web.reclaim_rx);
        }
    }
}

impl Drop for StreamDriver {
    fn drop(&mut self) {
        self.shutdown();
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
    stopped: Arc<AtomicBool>,
) {
    use crossbeam_channel::{RecvTimeoutError, TryRecvError};
    use std::time::Duration;
    let mut refilled = false;
    while !stopped.load(Ordering::Acquire) {
        // Keep filling while decoders make progress. A fixed wait after
        // every refill cannot sustain many high-playback rate streams.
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
                break;
            }
        }
        while let Ok(request) = receiver.try_recv() {
            if stopped.load(Ordering::Acquire) {
                break;
            }
            set.open(request);
        }
        drain_reclaims(&reclaim_rx);
        refilled = set.pump_round() > 0;
    }
    // Crossbeam retains buffered requests while the sender is alive, even
    // after its receiver disconnects. Release their permits before joining.
    while receiver.try_recv().is_ok() {}
    set.clear();
    drain_reclaims(&reclaim_rx);
}
