use super::queue::CapturedQueue;

use super::*;
use crate::transition::TransitionObserver;

#[derive(Debug)]
pub(super) struct Transitions {
    captured: CapturedQueue<(usize, TransitionObserver)>,
}

impl Transitions {
    pub(super) fn new(
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        Ok(Self {
            captured: CapturedQueue::new(
                acacia_audio_mixer::mixer::voice_table::MAX_VIRTUAL_VOICES,
                memory,
            )?,
        })
    }

    pub(super) fn bytes(mixer: &MixerEngine) -> usize {
        mixer.checkpoint_transitions().iter().flatten().count()
            * std::mem::size_of::<(usize, TransitionObserver)>()
    }
    test_access! {

        pub(super) fn capture(&self, mixer: &MixerEngine) -> bool {
            for (slot, group) in mixer.checkpoint_transitions().iter().enumerate() {
                if let Some(group) = group
                    && !self
                        .captured
                        .push((slot, TransitionObserver::capture(group)))
                {
                    return false;
                }
            }
            true
        }
    }

    pub(super) fn restore(&self, state: &mut RecordedMixerState) -> bool {
        let captured = self.captured.snapshot();
        if state.transitions.iter().flatten().count() != captured.len() {
            return false;
        }
        for (slot, observer) in captured {
            let Some(Some(transition)) = state.transitions.get_mut(*slot) else {
                return false;
            };
            observer.update(transition);
        }
        true
    }
}
