use super::*;
use crate::command_capture::transition::TransitionObserver;
use std::sync::OnceLock;

#[derive(Debug)]
pub(super) struct Transitions {
    sender: crossbeam_channel::Sender<(usize, TransitionObserver)>,
    receiver: crossbeam_channel::Receiver<(usize, TransitionObserver)>,
    saved: OnceLock<Vec<(usize, TransitionObserver)>>,
}

impl Transitions {
    pub(super) fn new() -> Self {
        let (sender, receiver) =
            crossbeam_channel::bounded(crate::mixer::voice_table::MAX_VIRTUAL_VOICES);
        Self {
            sender,
            receiver,
            saved: OnceLock::new(),
        }
    }

    pub(super) fn bytes(mixer: &MixerEngine) -> usize {
        mixer.checkpoint_transitions().iter().flatten().count()
            * std::mem::size_of::<(usize, TransitionObserver)>()
    }

    pub(super) fn capture(&self, mixer: &MixerEngine) -> bool {
        for (slot, group) in mixer.checkpoint_transitions().iter().enumerate() {
            if let Some(group) = group
                && self
                    .sender
                    .try_send((slot, TransitionObserver::capture(group)))
                    .is_err()
            {
                return false;
            }
        }
        true
    }

    pub(super) fn restore(&self, state: &mut RecordedMixerState) -> bool {
        let captured = self
            .saved
            .get_or_init(|| self.receiver.try_iter().collect());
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
