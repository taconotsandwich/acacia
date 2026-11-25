use acacia_audio_clock::FadeInternal;
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};

use super::{GraphRenderer, controls::GraphControl};

use crate::GraphReplacementState;
use acacia_audio_capture_api::FadeState;
use acacia_audio_clock::Fade;

use acacia_audio_core::AudioError;
use acacia_audio_core::memory::{MemoryReservation, arc_storage_bytes};

#[derive(Debug)]
pub struct ReplacementStatus {
    pub(crate) value: AtomicU8,
    _storage: MemoryReservation,
}

#[derive(Debug)]
pub struct GraphReplacement {
    pub(crate) renderer: Box<GraphRenderer>,
    pub(crate) status: Arc<ReplacementStatus>,
    pub(crate) at: u64,
    pub(crate) requested_fade: Fade,
    pub(crate) fade: FadeState,
    pub(crate) started: bool,
    pub(crate) complete: bool,
    _storage: MemoryReservation,
}

impl GraphReplacement {
    pub fn renderer(&self) -> &GraphRenderer {
        &self.renderer
    }

    pub fn renderer_mut(&mut self) -> &mut GraphRenderer {
        &mut self.renderer
    }

    pub fn at(&self) -> u64 {
        self.at
    }

    pub fn requested_fade(&self) -> Fade {
        self.requested_fade
    }

    pub fn fade(&self) -> &FadeState {
        &self.fade
    }

    pub fn started(&self) -> bool {
        self.started
    }

    pub fn complete(&self) -> bool {
        self.complete
    }

    pub fn recording_renderer(&self) -> &GraphRenderer {
        &self.renderer
    }

    pub fn sample_rate(&self) -> u32 {
        self.renderer.sample_rate()
    }

    pub fn has_control(&self) -> bool {
        self.renderer.control.is_some()
    }

    pub fn has_valid_history(&self) -> bool {
        let drained = self.renderer.tail_remaining == Some(0);
        self.complete == (self.started && !self.fade.active && drained)
            && (!self.started || self.fade.active || self.renderer.tail_remaining.is_some())
    }

    pub fn reject(&self) {
        self.status
            .value
            .store(GraphReplacementState::Rejected as u8, Ordering::Release);
    }

    pub fn begin_tail(&mut self) {
        self.renderer.begin_tail();
    }

    pub fn restore_history(&mut self, fade: FadeState, started: bool, complete: bool) {
        self.status.value.store(
            if started {
                GraphReplacementState::Active as u8
            } else {
                GraphReplacementState::Pending as u8
            },
            Ordering::Release,
        );
        self.fade = fade;
        self.started = started;
        self.complete = complete;
    }
}

impl Drop for GraphReplacement {
    fn drop(&mut self) {
        if !self.complete {
            self.reject();
        }
    }
}

/// A voice retains one old program while a prepared replacement crossfades and
/// drains. The mixer takes the completed payload and reclaims it off-thread.
#[derive(Debug)]
pub struct GraphVoice {
    current: Box<GraphRenderer>,
    replacement: Option<Box<GraphReplacement>>,
    pub(crate) control: Option<GraphControl>,
    _storage: MemoryReservation,
}

impl GraphVoice {
    pub fn recording_renderer(&self) -> &GraphRenderer {
        &self.current
    }

    pub fn recording_replacement(&self) -> Option<&GraphReplacement> {
        self.replacement.as_deref()
    }

    pub fn recording_renderers(&self) -> impl Iterator<Item = &GraphRenderer> {
        std::iter::once(self.current.as_ref()).chain(
            self.replacement
                .iter()
                .map(|replacement| replacement.renderer.as_ref()),
        )
    }

    pub fn recording_renderers_mut(&mut self) -> impl Iterator<Item = &mut GraphRenderer> {
        std::iter::once(self.current.as_mut()).chain(
            self.replacement
                .iter_mut()
                .map(|replacement| replacement.renderer.as_mut()),
        )
    }

    pub fn sample_rate(&self) -> u32 {
        self.current.sample_rate()
    }

    pub fn has_control(&self) -> bool {
        self.control.is_some()
    }
    test_access! {

        pub fn replace(
            &mut self,
            replacement: Box<GraphReplacement>,
        ) -> Result<(), Box<GraphReplacement>> {
            if self.replacement.is_some()
                || replacement.renderer.sample_rate() != self.sample_rate()
                || replacement.renderer.channels() != self.channels()
                || replacement.renderer.control.is_some()
            {
                replacement.reject();
                return Err(replacement);
            }
            self.replacement = Some(replacement);
            Ok(())
        }
    }

    pub fn begin_tail(&mut self) {
        self.current.begin_tail();
        if let Some(replacement) = &mut self.replacement {
            replacement.renderer.begin_tail();
        }
    }
    test_access! {

        pub fn sample(
            &mut self,
            sample: u64,
            playback_rate: f32,
        ) -> ([f32; acacia_audio_core::MAX_AUDIO_CHANNELS], bool, u64) {
            let Some(replacement) = &mut self.replacement else {
                return self.current.sample(sample, playback_rate);
            };
            if replacement.complete {
                return self.current.sample(sample, playback_rate);
            }
            if !replacement.started {
                if sample < replacement.at {
                    let (audio, _, missing) = self.current.sample(sample, playback_rate);
                    return (audio, false, missing);
                }
                std::mem::swap(&mut self.current, &mut replacement.renderer);
                replacement.started = true;
                replacement
                    .status
                    .value
                    .store(GraphReplacementState::Active as u8, Ordering::Release);
            }
            let weight = replacement.fade.advance();
            if !replacement.fade.active {
                replacement.renderer.begin_tail();
            }
            let (old, old_ended, old_missing) = replacement.renderer.sample(sample, playback_rate);
            let (new, new_ended, new_missing) = self.current.sample(sample, playback_rate);
            replacement.complete = !replacement.fade.active && old_ended;
            let audio =
                std::array::from_fn(|channel| old[channel] * (1.0 - weight) + new[channel] * weight);
            (
                audio,
                replacement.complete && new_ended,
                old_missing.saturating_add(new_missing),
            )
        }
    }

    pub fn take_retired(&mut self) -> Option<Box<GraphReplacement>> {
        if !self
            .replacement
            .as_ref()
            .is_some_and(|replacement| replacement.complete)
        {
            return None;
        }
        let retired = self.replacement.take().expect("completed replacement");
        retired
            .status
            .value
            .store(GraphReplacementState::Complete as u8, Ordering::Release);
        Some(retired)
    }
}

pub trait GraphVoiceInternal: Sized {
    fn channels(&self) -> usize;

    fn new(renderer: Box<GraphRenderer>) -> Result<Box<Self>, AudioError>;
    fn take_control(&mut self) -> Option<GraphControl>;
}

impl GraphVoiceInternal for GraphVoice {
    fn channels(&self) -> usize {
        self.current.channels()
    }

    fn new(mut renderer: Box<GraphRenderer>) -> Result<Box<Self>, AudioError> {
        let storage = renderer
            ._storage
            .reserve_additional(size_of::<Self>() as u64)?;
        Ok(Box::new(Self {
            control: renderer.control.take(),
            current: renderer,
            replacement: None,
            _storage: storage,
        }))
    }
    fn take_control(&mut self) -> Option<GraphControl> {
        self.control.take()
    }
}

pub trait GraphReplacementInternal: Sized {
    fn new(renderer: Box<GraphRenderer>, at: u64, fade: Fade) -> Result<Box<Self>, AudioError>;
    fn status_handle(&self) -> Arc<ReplacementStatus>;
}

impl GraphReplacementInternal for GraphReplacement {
    fn new(renderer: Box<GraphRenderer>, at: u64, fade: Fade) -> Result<Box<Self>, AudioError> {
        let storage = renderer
            ._storage
            .reserve_additional(size_of::<Self>() as u64)?;
        let status_storage =
            storage.reserve_additional(arc_storage_bytes::<ReplacementStatus>() as u64)?;
        let duration = fade.duration_samples(renderer.sample_rate());
        Ok(Box::new(Self {
            renderer,
            at,
            requested_fade: fade,
            status: Arc::new(ReplacementStatus {
                value: AtomicU8::new(GraphReplacementState::Pending as u8),
                _storage: status_storage,
            }),
            fade: FadeState::new_fade_in(duration, fade.shape),
            started: false,
            complete: false,
            _storage: storage,
        }))
    }
    fn status_handle(&self) -> Arc<ReplacementStatus> {
        Arc::clone(&self.status)
    }
}
