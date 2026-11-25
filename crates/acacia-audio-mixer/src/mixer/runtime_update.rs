use acacia_audio_clock::transport::{Mailbox, RuntimeReceiver};

use crate::{mixer::graph::BusGraph, state::RuntimeAudioCommand};
use acacia_audio_voice::voice::monitor::PlaybackState;

#[derive(Debug)]
pub struct RuntimeUpdate {
    pub(crate) generation: u64,
    pub(crate) receiver: Option<RuntimeReceiver<RuntimeAudioCommand>>,
    pub(crate) graph: Option<Box<BusGraph>>,
}

impl Drop for RuntimeUpdate {
    fn drop(&mut self) {
        if let Some(receiver) = &mut self.receiver {
            while let Ok(queued) = receiver.pop() {
                queued.command.report_retired(PlaybackState::Stopped, 0);
            }
        }
    }
}

#[derive(Default)]
pub struct RuntimeMailbox(Mailbox<RuntimeUpdate>);

impl RuntimeMailbox {
    pub fn publish(
        &self,
        generation: u64,
        receiver: RuntimeReceiver<RuntimeAudioCommand>,
        graph: Box<BusGraph>,
    ) {
        self.0.put(Box::new(RuntimeUpdate {
            generation,
            receiver: Some(receiver),
            graph: Some(graph),
        }));
    }

    pub fn take(&self) -> Option<Box<RuntimeUpdate>> {
        self.0.take()
    }
}
