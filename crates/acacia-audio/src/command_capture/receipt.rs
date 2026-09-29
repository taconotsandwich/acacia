use std::sync::{
    Arc,
    atomic::{AtomicU8, AtomicU64, Ordering},
};

use super::{AudioCommandApplication, AudioCommandDisposition};
use crate::AudioCommand;

#[derive(Debug, Default)]
pub(crate) struct Receipt {
    state: AtomicU8,
    mixer: AtomicU64,
    order: AtomicU64,
    block: AtomicU64,
    frame: AtomicU64,
    sample: AtomicU64,
}

impl Receipt {
    pub(crate) fn applied(&self, at: AudioCommandApplication) {
        self.mixer.store(at.mixer, Ordering::Relaxed);
        self.order.store(at.order, Ordering::Relaxed);
        self.block.store(at.render_block, Ordering::Relaxed);
        self.frame.store(at.render_frame, Ordering::Relaxed);
        self.sample.store(at.dsp_sample, Ordering::Relaxed);
        self.state.store(1, Ordering::Release);
    }

    pub(crate) fn discarded(&self) {
        let _ = self
            .state
            .compare_exchange(0, 2, Ordering::Release, Ordering::Relaxed);
    }

    pub(crate) fn read(&self) -> (AudioCommandDisposition, Option<AudioCommandApplication>) {
        match self.state.load(Ordering::Acquire) {
            1 => (
                AudioCommandDisposition::Dispatched,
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
    pub(crate) command: Option<AudioCommand>,
    pub(crate) receipt: Arc<Receipt>,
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
}

impl Default for RenderPosition {
    fn default() -> Self {
        static NEXT_MIXER: AtomicU64 = AtomicU64::new(1);
        Self {
            mixer: NEXT_MIXER.fetch_add(1, Ordering::Relaxed),
            order: 0,
            block: 0,
            frame: 0,
        }
    }
}

impl RenderPosition {
    pub(crate) fn advance(&mut self, frames: usize) {
        if frames != 0 {
            self.block = self.block.saturating_add(1);
            self.frame = self.frame.saturating_add(frames as u64);
        }
    }

    pub(crate) fn command(&mut self, dsp_sample: u64) -> AudioCommandApplication {
        let at = AudioCommandApplication {
            mixer: self.mixer,
            order: self.order,
            render_block: self.block,
            render_frame: self.frame,
            dsp_sample,
        };
        self.order = self.order.saturating_add(1);
        at
    }
}
