use std::sync::{
    Arc,
    atomic::{AtomicU8, AtomicU64, Ordering},
};

use super::{AudioCommandApplication, AudioCommandDisposition};
use crate::AudioCommand;
use acacia_audio_capture_api::{AudioRecordedRenderBlock, Timeline};
test_access! {

#[derive(Debug)]
pub(crate) struct Receipt {
    state: AtomicU8,
    mixer: AtomicU64,
    order: AtomicU64,
    block: AtomicU64,
    frame: AtomicU64,
    sample: AtomicU64,
    _storage: acacia_audio_core::memory::MemoryReservation,
}
}

impl Receipt {
    pub(crate) fn new(
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        let storage = acacia_audio_capture_api::storage::reserve::<Self, ()>(0, memory)?;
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

    pub(crate) fn applied(&self, at: AudioCommandApplication, rejected: bool) {
        self.mixer.store(at.mixer, Ordering::Relaxed);
        self.order.store(at.order, Ordering::Relaxed);
        self.block.store(at.render_block, Ordering::Relaxed);
        self.frame.store(at.render_frame, Ordering::Relaxed);
        self.sample.store(at.dsp_sample, Ordering::Relaxed);
        self.state
            .store(if rejected { 3 } else { 1 }, Ordering::Release);
    }

    pub(crate) fn discarded(&self) {
        let _ = self
            .state
            .compare_exchange(0, 2, Ordering::Release, Ordering::Relaxed);
    }

    pub(crate) fn read(&self) -> (AudioCommandDisposition, Option<AudioCommandApplication>) {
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

/// Internal transport envelope. Its allocation is reclaimed off the renderer.
#[derive(Debug)]
pub struct CapturedCommand {
    pub(crate) checkpoint: Option<Arc<super::checkpoint::Checkpoint>>,
    #[cfg(feature = "test-support")]
    pub command: Option<AudioCommand>,
    #[cfg(not(feature = "test-support"))]
    pub(crate) command: Option<AudioCommand>,
    pub(crate) receipt: Arc<Receipt>,
    pub(crate) timeline: Arc<Timeline>,
    pub(crate) _storage: acacia_audio_core::memory::MemoryReservation,
}

impl Drop for CapturedCommand {
    fn drop(&mut self) {
        self.receipt.discarded();
    }
}

#[derive(Debug)]
pub(crate) struct RenderPosition {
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
    pub(crate) fn restore(&mut self, at: AudioCommandApplication) {
        self.mixer = at.mixer;
        self.order = at.order;
        self.block = at.render_block;
        self.frame = at.render_frame;
    }
    pub(crate) fn current(&self, dsp_sample: u64) -> AudioCommandApplication {
        AudioCommandApplication {
            mixer: self.mixer,
            order: self.order,
            render_block: self.block,
            render_frame: self.frame,
            dsp_sample,
        }
    }
    pub(crate) fn frame(&self) -> u64 {
        self.frame
    }

    pub(crate) fn begin_render(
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

    pub(crate) fn finish_render(&self, ticket: Option<(usize, AudioRecordedRenderBlock)>) {
        if let Some((index, block)) = ticket {
            self.timeline
                .as_ref()
                .expect("render retains its timeline")
                .finish(index, block);
        }
    }

    pub(crate) fn attach(&mut self, timeline: &Arc<Timeline>) -> Option<Arc<Timeline>> {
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

    pub(crate) fn stopped(&self) -> bool {
        self.timeline
            .as_ref()
            .is_some_and(|timeline| !timeline.active())
    }

    pub(crate) fn retire(&mut self) -> Option<Arc<Timeline>> {
        if self.stopped() {
            self.timeline.take()
        } else {
            None
        }
    }

    pub(crate) fn dispatched(&mut self) {
        self.order = self.order.saturating_add(1);
    }

    pub(crate) fn command(&self, dsp_sample: u64) -> AudioCommandApplication {
        AudioCommandApplication {
            mixer: self.mixer,
            order: self.order.saturating_sub(1),
            render_block: self.block,
            render_frame: self.frame,
            dsp_sample,
        }
    }
}
