use crossbeam_channel::{Receiver, Sender, TrySendError};

use super::diagnostics::AudioDiagnostics;
use super::state::ActiveVoice;
use super::voice_table::MAX_PHYSICAL_VOICES;
use crate::command::{AudioCommand, SpatialParams};

const RECLAIM_QUEUE_SPARE: usize = 64;

#[derive(Debug)]
pub(crate) enum Reclaim {
    Voice(ActiveVoice),
    Command(AudioCommand),
    Spatial(SpatialParams),
    Effect(Box<dyn crate::dsp::DspEffect>),
    Graph(Box<crate::mixer::graph::BusGraph>),
}

#[derive(Debug)]
pub(crate) struct Reclaimer {
    sender: Sender<Reclaim>,
    pending: Box<[Option<Reclaim>]>,
    diagnostics: AudioDiagnostics,
    voice_reserve: usize,
}

impl Reclaimer {
    pub(crate) fn new(
        sender: Sender<Reclaim>,
        physical_voices: usize,
        diagnostics: AudioDiagnostics,
    ) -> Self {
        let mut pending = Vec::with_capacity(reclaim_capacity(physical_voices));
        pending.resize_with(reclaim_capacity(physical_voices), || None);
        Self {
            sender,
            pending: pending.into_boxed_slice(),
            diagnostics,
            voice_reserve: 2 * physical_voices.clamp(1, MAX_PHYSICAL_VOICES),
        }
    }

    pub(crate) fn prepare_command(&mut self) -> bool {
        self.retry_pending();
        // Keep room for every active and scheduled voice even if the worker
        // stops draining. A command can retire at most two additional objects.
        let available = self.pending.iter().filter(|slot| slot.is_none()).count();
        if available >= self.voice_reserve + 2 {
            true
        } else {
            self.diagnostics.record_reclaim_overflow();
            false
        }
    }

    pub(crate) fn retry_pending(&mut self) {
        for slot in &mut self.pending {
            let Some(reclaim) = slot.take() else {
                continue;
            };
            match self.sender.try_send(reclaim) {
                Ok(()) => {}
                Err(TrySendError::Full(reclaim) | TrySendError::Disconnected(reclaim)) => {
                    *slot = Some(reclaim);
                    break;
                }
            }
        }
    }

    pub(crate) fn defer(&mut self, reclaim: Reclaim) {
        let reclaim = match self.sender.try_send(reclaim) {
            Ok(()) => return,
            Err(TrySendError::Full(reclaim) | TrySendError::Disconnected(reclaim)) => reclaim,
        };
        let slot = self
            .pending
            .iter_mut()
            .find(|slot| slot.is_none())
            .expect("command admission reserves voice reclamation capacity");
        *slot = Some(reclaim);
    }
}

pub(crate) fn reclaim_channel(physical_voices: usize) -> (Sender<Reclaim>, Receiver<Reclaim>) {
    crossbeam_channel::bounded(reclaim_capacity(physical_voices))
}

pub(crate) fn drain_reclaims(receiver: &Receiver<Reclaim>) -> usize {
    let mut drained = 0;
    while let Ok(reclaim) = receiver.try_recv() {
        match reclaim {
            Reclaim::Voice(voice) => drop(voice),
            Reclaim::Command(command) => drop(command),
            Reclaim::Spatial(spatial) => drop(spatial),
            Reclaim::Effect(effect) => drop(effect),
            Reclaim::Graph(graph) => drop(graph),
        }
        drained += 1;
    }
    drained
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub(crate) fn drain_reclaims_until_disconnected(receiver: Receiver<Reclaim>) {
    while let Ok(reclaim) = receiver.recv() {
        drop(reclaim);
    }
}

fn reclaim_capacity(physical_voices: usize) -> usize {
    2 * physical_voices.clamp(1, MAX_PHYSICAL_VOICES) + RECLAIM_QUEUE_SPARE
}

#[cfg(all(test, not(all(target_arch = "wasm32", target_os = "unknown"))))]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::command::VoiceStart;
    use crate::voice::source::VoiceSource;
    use crate::VoiceId;

    #[test]
    fn blocking_drain_drops_queued_payloads_after_senders_disconnect() {
        let samples: Arc<[f32]> = Arc::from([0.0]);
        let weak_samples = Arc::downgrade(&samples);
        let (sender, receiver) = crossbeam_channel::bounded(1);
        sender
            .send(Reclaim::Command(AudioCommand::PlayVoice {
                voice_id: VoiceId(1),
                source: VoiceSource::Buffer,
                clip_data: samples,
                clip_sample_rate: 48_000,
                clip_channels: 1,
                start: VoiceStart::default(),
            }))
            .expect("the reclaim queue has one slot");
        drop(sender);

        drain_reclaims_until_disconnected(receiver);

        assert!(weak_samples.upgrade().is_none());
    }
}
