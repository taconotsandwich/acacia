use std::fmt;
use std::sync::{
    Arc,
    atomic::{AtomicU8, AtomicU64, Ordering},
};

use crate::{AudioCommandApplication, AudioCommandDisposition, AudioRecordedRenderBlock, Timeline};
use acacia_audio_core::memory::MemoryReservation;

/// Settles once per captured command: queued, then dispatched, rejected or discarded.
#[derive(Debug)]
pub struct Receipt {
    state: AtomicU8,
    mixer: AtomicU64,
    order: AtomicU64,
    block: AtomicU64,
    frame: AtomicU64,
    sample: AtomicU64,
    _storage: MemoryReservation,
}

impl Receipt {
    pub fn new(
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        let storage = crate::storage::reserve::<Self, ()>(0, memory)?;
        Ok(Self {
            state: AtomicU8::new(0),
            mixer: AtomicU64::new(0),
            order: AtomicU64::new(0),
            block: AtomicU64::new(0),
            frame: AtomicU64::new(0),
            sample: AtomicU64::new(0),
            _storage: storage,
        })
    }

    pub fn applied(&self, at: AudioCommandApplication, rejected: bool) {
        self.mixer.store(at.mixer, Ordering::Relaxed);
        self.order.store(at.order, Ordering::Relaxed);
        self.block.store(at.render_block, Ordering::Relaxed);
        self.frame.store(at.render_frame, Ordering::Relaxed);
        self.sample.store(at.dsp_sample, Ordering::Relaxed);
        self.state
            .store(if rejected { 3 } else { 1 }, Ordering::Release);
    }

    pub fn discarded(&self) {
        let _ = self
            .state
            .compare_exchange(0, 2, Ordering::Release, Ordering::Relaxed);
    }

    pub fn read(&self) -> (AudioCommandDisposition, Option<AudioCommandApplication>) {
        match self.state.load(Ordering::Acquire) {
            state @ (1 | 3) => (
                if state == 3 {
                    AudioCommandDisposition::Rejected
                } else {
                    AudioCommandDisposition::Dispatched
                },
                Some(AudioCommandApplication {
                    mixer: self.mixer.load(Ordering::Relaxed),
                    order: self.order.load(Ordering::Relaxed),
                    render_block: self.block.load(Ordering::Relaxed),
                    render_frame: self.frame.load(Ordering::Relaxed),
                    dsp_sample: self.sample.load(Ordering::Relaxed),
                }),
            ),
            2 => (AudioCommandDisposition::Discarded, None),
            _ => (AudioCommandDisposition::Queued, None),
        }
    }
}

/// Writes the engine state a capture starts from, on the render thread.
pub trait CheckpointCapture<E: ?Sized>: fmt::Debug + Send + Sync {
    fn capture(&self, engine: &mut E);
}

/// Records each command a control-thread sink sends to the engine.
pub trait CommandRecorder<C>: Send + Sync {
    /// Sends `command` through `send`, wrapped for capture while recording.
    /// On a full queue the unwrapped command comes back.
    fn submit(
        &self,
        command: C,
        sample: u64,
        send: &mut dyn FnMut(C) -> Result<(), C>,
    ) -> Result<(), C>;
}

/// Internal transport envelope. Its allocation is reclaimed off the renderer.
pub struct CapturedCommand<C, E: ?Sized> {
    pub checkpoint: Option<Arc<dyn CheckpointCapture<E>>>,
    pub command: Option<C>,
    pub receipt: Arc<Receipt>,
    pub timeline: Arc<Timeline>,
    pub storage: MemoryReservation,
}

impl<C: fmt::Debug, E: ?Sized> fmt::Debug for CapturedCommand<C, E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CapturedCommand")
            .field("checkpoint", &self.checkpoint)
            .field("command", &self.command)
            .field("receipt", &self.receipt)
            .field("timeline", &self.timeline)
            .field("storage", &self.storage)
            .finish()
    }
}

impl<C, E: ?Sized> Drop for CapturedCommand<C, E> {
    fn drop(&mut self) {
        self.receipt.discarded();
    }
}

/// The engine's command and render-block position, stamped on receipts.
#[derive(Debug)]
pub struct RenderPosition {
    mixer: u64,
    order: u64,
    block: u64,
    frame: u64,
    timeline: Option<Arc<Timeline>>,
}

impl Default for RenderPosition {
    fn default() -> Self {
        static NEXT_MIXER: AtomicU64 = AtomicU64::new(1);
        Self {
            mixer: NEXT_MIXER.fetch_add(1, Ordering::Relaxed),
            order: 0,
            block: 0,
            frame: 0,
            timeline: None,
        }
    }
}

impl RenderPosition {
    pub fn restore(&mut self, at: AudioCommandApplication) {
        self.mixer = at.mixer;
        self.order = at.order;
        self.block = at.render_block;
        self.frame = at.render_frame;
    }
    pub fn current(&self, dsp_sample: u64) -> AudioCommandApplication {
        AudioCommandApplication {
            mixer: self.mixer,
            order: self.order,
            render_block: self.block,
            render_frame: self.frame,
            dsp_sample,
        }
    }
    pub fn frame(&self) -> u64 {
        self.frame
    }

    pub fn begin_render(
        &mut self,
        frames: usize,
        channels: usize,
        sample_rate: u32,
        dsp_sample: u64,
        paused: bool,
        max_frames: usize,
    ) -> Option<(usize, AudioRecordedRenderBlock)> {
        if frames == 0 {
            return None;
        }
        let ticket = self
            .timeline
            .as_ref()
            .and_then(|timeline| timeline.claim())
            .map(|index| {
                (
                    index,
                    AudioRecordedRenderBlock {
                        mixer: self.mixer,
                        render_block: self.block,
                        render_frame: self.frame,
                        dsp_sample,
                        frames,
                        max_frames,
                        sample_rate,
                        channels: channels as u16,
                        paused,
                    },
                )
            });
        if frames != 0 {
            self.block = self.block.saturating_add(1);
            self.frame = self.frame.saturating_add(frames as u64);
        }
        ticket
    }

    pub fn finish_render(&self, ticket: Option<(usize, AudioRecordedRenderBlock)>) {
        if let Some((index, block)) = ticket {
            self.timeline
                .as_ref()
                .expect("render retains its timeline")
                .finish(index, block);
        }
    }

    pub fn attach(&mut self, timeline: &Arc<Timeline>) -> Option<Arc<Timeline>> {
        if !timeline.active()
            || self
                .timeline
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, timeline))
        {
            None
        } else {
            self.timeline.replace(Arc::clone(timeline))
        }
    }

    pub fn stopped(&self) -> bool {
        self.timeline
            .as_ref()
            .is_some_and(|timeline| !timeline.active())
    }

    pub fn retire(&mut self) -> Option<Arc<Timeline>> {
        if self.stopped() {
            self.timeline.take()
        } else {
            None
        }
    }

    pub fn dispatched(&mut self) {
        self.order = self.order.saturating_add(1);
    }

    pub fn command(&self, dsp_sample: u64) -> AudioCommandApplication {
        AudioCommandApplication {
            mixer: self.mixer,
            order: self.order.saturating_sub(1),
            render_block: self.block,
            render_frame: self.frame,
            dsp_sample,
        }
    }
}
