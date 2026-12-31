use acacia_audio_codec::StreamBufferOptionsInternal;
use acacia_audio_core::engine::Validate;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crossbeam_channel::{Receiver, Sender};

use crate::stream::diagnostics::AudioDiagnostics;
use crate::stream::reclaim::ReclaimDrainer;

use crate::voice::stream::{StreamingVoiceConsumer, streaming_voice_with_capacity};

use acacia_audio_clock::DspClock;

use acacia_audio_core::{AudioCodec, AudioError, RenderLimits};

use acacia_audio_codec::stream::decoder::codec_enabled;

use super::set::{StreamCounter, StreamPermit, StreamRequest, StreamSet};

use acacia_audio_codec::stream::source::StreamSource;

use super::storage::PreparedStreamRequest;

#[cfg(feature = "test-support")]
pub mod storage;
#[cfg(not(feature = "test-support"))]
mod storage;

use storage::WorkerStorage;

/// Everything a stream needs to start decoding a clip for one voice.
pub struct StreamOpen {
    pub memory: acacia_audio_core::AudioMemory,
    pub source: StreamSource,
    pub codec: AudioCodec,
    pub source_rate: u32,
    pub channels: u16,
    pub buffers: acacia_audio_codec::stream::buffers::AudioStreamBufferOptions,
    pub start_frame: u64,
    pub looping: bool,
    pub loop_region: Option<std::ops::Range<u64>>,
    pub total_frames: u64,
}

pub struct StreamDriver {
    sender: Sender<PreparedStreamRequest>,
    #[cfg(feature = "test-support")]
    pub count: Arc<StreamCounter>,
    #[cfg(not(feature = "test-support"))]
    count: Arc<StreamCounter>,
    capacity: usize,
    #[cfg(feature = "test-support")]
    pub shared: Arc<SharedDriver>,
    #[cfg(not(feature = "test-support"))]
    shared: Arc<SharedDriver>,
    #[cfg(feature = "test-support")]
    pub decoded_frames: usize,
    #[cfg(not(feature = "test-support"))]
    decoded_frames: usize,
    #[cfg(not(target_arch = "wasm32"))]
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
    _storage: acacia_audio_core::memory::MemoryReservation,
}
pub struct SharedDriver {
    clock: Arc<DspClock>,
    stopped: AtomicBool,
    #[cfg(feature = "test-support")]
    pub state: Mutex<DriverState>,
    #[cfg(not(feature = "test-support"))]
    state: Mutex<DriverState>,
    storage: Arc<acacia_audio_core::memory::MemoryReservation>,
}
pub struct DriverState {
    buffers: Option<acacia_audio_codec::stream::buffers::AudioStreamBufferOptions>,
    #[cfg(feature = "test-support")]
    pub receiver: Receiver<PreparedStreamRequest>,
    #[cfg(not(feature = "test-support"))]
    receiver: Receiver<PreparedStreamRequest>,
    set: StreamSet,
    reclaim_rx: Arc<dyn ReclaimDrainer>,
    _queue_storage: acacia_audio_core::memory::MemoryReservation,
}

impl StreamDriver {
    pub fn new<R: ReclaimDrainer + 'static>(
        capacity: usize,
        diagnostics: AudioDiagnostics,
        reclaim_rx: R,
        clock: Arc<DspClock>,
        limits: RenderLimits,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Arc<Self>, AudioError> {
        let capacity = capacity.clamp(1, 256);
        let storage = WorkerStorage::new(2 * capacity, memory)?;
        // A seek or loop change opens a replacement stream while the old one
        // still plays, so the set holds one extra stream per voice.
        let set = StreamSet::new(2 * capacity, diagnostics, memory)?;
        let (sender, receiver) = crossbeam_channel::bounded(2 * capacity);
        let shared = Arc::new(SharedDriver {
            clock,
            stopped: AtomicBool::new(false),
            state: Mutex::new(DriverState {
                buffers: None,
                receiver,
                set,
                reclaim_rx: Arc::new(reclaim_rx),
                _queue_storage: storage.queue,
            }),
            storage: Arc::new(storage.shared),
        });
        let driver = Arc::new(Self {
            sender,
            count: StreamCounter::with_storage(storage.counter),
            capacity,
            shared,
            decoded_frames: RenderLimits {
                max_source_channels: 1,
                ..limits.normalized()
            }
            .decoded_capacity(),
            #[cfg(not(target_arch = "wasm32"))]
            thread: std::sync::Mutex::new(None),
            _storage: storage.driver,
        });
        #[cfg(not(target_arch = "wasm32"))]
        {
            let decoding = Arc::clone(&driver.shared);
            let thread = std::thread::Builder::new()
                .name("acacia-audio-stream".into())
                .spawn(move || run(decoding))?;
            *driver.thread.lock().expect("audio stream worker") = Some(thread);
        }
        Ok(driver)
    }

    /// Open a stream for a new voice. Fails with `NoVoiceSlot` once
    /// `capacity` streams are open.
    pub fn open(
        &self,
        open: StreamOpen,
    ) -> Result<(StreamingVoiceConsumer, Option<StreamingVoiceConsumer>), AudioError> {
        self.request(open, self.capacity, None)
    }

    /// Open a replacement stream for a voice that seeks or changes its loop.
    /// The old stream stays open until the mixer swaps, so replacements may
    /// use the extra slots beyond `capacity`.
    pub fn reopen(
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
        if self.shared.stopped.load(Ordering::Acquire) {
            return Err(AudioError::CommandQueueFull);
        }
        open.buffers.validate()?;
        if !codec_enabled(open.codec) {
            return Err(AudioError::UnsupportedFormat(format!(
                "{:?} decoder is disabled",
                open.codec
            )));
        }
        let permit = StreamPermit::acquire(&self.count, permit_cap)?;
        let ring_frames = open.buffers.capacity_frames(open.source_rate)?;
        let (mut producer, mut consumer) = streaming_voice_with_capacity(
            open.source_rate,
            open.channels,
            ring_frames,
            self.decoded_frames.max(ring_frames),
            None,
            Some(&open.memory),
        )?;
        consumer.set_decoder(
            Arc::downgrade(&self.shared),
            Arc::clone(&self.shared.clock),
            Arc::clone(&self.shared.storage),
        );
        let start_frame = super::prefetch::fill(&open, &mut producer);
        let (release, release_consumer) = if open
            .loop_region
            .as_ref()
            .is_some_and(|region| region.end < open.total_frames)
        {
            let (producer, mut consumer) = streaming_voice_with_capacity(
                open.source_rate,
                open.channels,
                ring_frames,
                self.decoded_frames.max(ring_frames),
                None,
                Some(&open.memory),
            )?;
            consumer.set_decoder(
                Arc::downgrade(&self.shared),
                Arc::clone(&self.shared.clock),
                Arc::clone(&self.shared.storage),
            );
            (Some(producer), Some(consumer))
        } else {
            (None, None)
        };
        self.enqueue(StreamRequest {
            restart,
            buffers: open.buffers,
            source: open.source,
            codec: open.codec,
            source_rate: open.source_rate,
            start_frame,
            looping: open.looping,
            loop_region: open.loop_region,
            release,
            producer,
            permit,
        })?;
        Ok((consumer, release_consumer))
    }

    pub fn configure_buffers(
        &self,
        options: acacia_audio_codec::stream::buffers::AudioStreamBufferOptions,
    ) -> Result<(), AudioError> {
        options.validate()?;
        let mut state = self.shared.state.lock().expect("audio stream configuration");
        if self.shared.stopped.load(Ordering::Acquire) {
            return Err(AudioError::CommandQueueFull);
        }
        while let Ok(request) = state.receiver.try_recv() {
            state.set.open(request);
        }
        state.set.configure_buffers(options)?;
        state.buffers = Some(options);
        Ok(())
    }
    pub fn enqueue(&self, request: StreamRequest) -> Result<(), AudioError> {
        let mut request = request.prepare()?;
        {
            // The receiver is shared with manual rendering and outlives worker
            // shutdown. Admission must serialize with the final queue drain.
            let state = self.shared.state.lock().expect("audio stream admission");
            if self.shared.stopped.load(Ordering::Acquire) {
                return Err(AudioError::CommandQueueFull);
            }
            // Preparation can race a global policy change. Apply the latest policy
            // before enqueueing; these consumers have not been handed to playback.
            if let Some(buffers) = state.buffers {
                request.configure(buffers)?;
            }
            self.sender
                .try_send(request)
                .map_err(|_| AudioError::CommandQueueFull)?;
        }
        // The worker may be in its idle wait, so each admitted request wakes
        // it, after the admission lock it will take is released.
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(thread) = self.thread.lock().expect("audio stream worker").as_ref() {
            thread.thread().unpark();
        }
        Ok(())
    }

    #[cfg(target_arch = "wasm32")]
    pub fn pump(&self) {
        if self.shared.stopped.load(Ordering::Acquire) {
            return;
        }
        self.shared.pump(false);
    }

    pub fn shutdown(&self) {
        self.shared.stopped.store(true, Ordering::Release);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(thread) = self.thread.lock().expect("audio stream worker shutdown").take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.shared.clear();
        }
    }
}

impl Drop for StreamDriver {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// How long the worker leaves its open streams before it looks at them again.
/// A reader drains a ring without telling the worker.
#[cfg(not(target_arch = "wasm32"))]
const REFILL_WAIT: std::time::Duration = std::time::Duration::from_millis(2);

/// How long the worker sleeps with no stream open. A request wakes it at
/// once; the wait bounds how long a reclaimed object lies in the queue while
/// no renderer drains it.
#[cfg(not(target_arch = "wasm32"))]
const IDLE_WAIT: std::time::Duration = std::time::Duration::from_millis(100);

#[cfg(not(target_arch = "wasm32"))]
fn run(shared: Arc<SharedDriver>) {
    while !shared.stopped.load(Ordering::Acquire) {
        if shared.pump(false) == 0 {
            std::thread::park_timeout(shared.wait_after_empty_round());
        }
    }
    shared.clear();
}

impl SharedDriver {
    pub(crate) fn pump(&self, manual: bool) -> usize {
        let mut state = self.state.lock().expect("audio decoder owner");
        while let Ok(request) = state.receiver.try_recv() {
            state.set.open(request);
        }
        state.reclaim_rx.drain();
        state.set.pump_round(manual)
    }

    /// How long the worker waits after a round that decoded nothing.
    #[cfg(not(target_arch = "wasm32"))]
    fn wait_after_empty_round(&self) -> std::time::Duration {
        if self.state.lock().expect("audio decoder owner").set.has_open_stream() {
            REFILL_WAIT
        } else {
            IDLE_WAIT
        }
    }

    fn clear(&self) {
        let mut state = self.state.lock().expect("audio decoder shutdown");
        while state.receiver.try_recv().is_ok() {}
        state.set.clear();
        state.reclaim_rx.drain();
    }
}

#[cfg(all(test, feature = "wav", not(target_arch = "wasm32")))]
#[path = "../tests/stream/worker.rs"]
mod tests;
