use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};

use super::{GraphRenderer, controls::GraphControl};
use crate::{Fade, GraphReplacementState, voice::fade::FadeState};

#[derive(Debug)]
pub struct GraphReplacement {
    pub(crate) renderer: Box<GraphRenderer>,
    pub(crate) status: Arc<AtomicU8>,
    pub(crate) at: u64,
    pub(crate) requested_fade: Fade,
    pub(crate) fade: FadeState,
    pub(crate) started: bool,
    pub(crate) complete: bool,
}

impl GraphReplacement {
    pub(crate) fn has_valid_history(&self) -> bool {
        let drained = self.renderer.tail_remaining == Some(0);
        self.complete == (self.started && !self.fade.active && drained)
            && (!self.started || self.fade.active || self.renderer.tail_remaining.is_some())
    }

    pub(crate) fn new(renderer: Box<GraphRenderer>, at: u64, fade: Fade) -> Self {
        let duration = fade.duration_samples(renderer.sample_rate());
        Self {
            renderer,
            at,
            requested_fade: fade,
            status: Arc::new(AtomicU8::new(GraphReplacementState::Pending as u8)),
            fade: FadeState::new_fade_in(duration, fade.shape),
            started: false,
            complete: false,
        }
    }

    pub(crate) fn reject(&self) {
        self.status
            .store(GraphReplacementState::Rejected as u8, Ordering::Release);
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
}

impl GraphVoice {
    pub(crate) fn recording_renderer(&self) -> &GraphRenderer {
        &self.current
    }

    pub(crate) fn recording_replacement(&self) -> Option<&GraphReplacement> {
        self.replacement.as_deref()
    }

    pub(crate) fn recording_renderers(&self) -> impl Iterator<Item = &GraphRenderer> {
        std::iter::once(self.current.as_ref()).chain(
            self.replacement
                .iter()
                .map(|replacement| replacement.renderer.as_ref()),
        )
    }

    pub(crate) fn recording_renderers_mut(&mut self) -> impl Iterator<Item = &mut GraphRenderer> {
        std::iter::once(self.current.as_mut()).chain(
            self.replacement
                .iter_mut()
                .map(|replacement| replacement.renderer.as_mut()),
        )
    }

    pub(crate) fn new(mut renderer: Box<GraphRenderer>) -> Self {
        Self {
            control: renderer.control.take(),
            current: renderer,
            replacement: None,
        }
    }

    pub(crate) fn sample_rate(&self) -> u32 {
        self.current.sample_rate()
    }
    pub(crate) fn channels(&self) -> usize {
        self.current.channels()
    }

    pub(crate) fn replace(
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

    pub(crate) fn begin_tail(&mut self) {
        self.current.begin_tail();
        if let Some(replacement) = &mut self.replacement {
            replacement.renderer.begin_tail();
        }
    }

    pub(crate) fn sample(
        &mut self,
        sample: u64,
        playback_rate: f32,
    ) -> ([f32; crate::MAX_AUDIO_CHANNELS], bool, u64) {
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

    pub(crate) fn take_retired(&mut self) -> Option<Box<GraphReplacement>> {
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
            .store(GraphReplacementState::Complete as u8, Ordering::Release);
        Some(retired)
    }
}
