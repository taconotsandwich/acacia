use acacia_audio_clock::transport::{Mailbox, RuntimeReceiver};

use crate::{mixer::graph::BusGraph, state::RuntimeAudioCommand};
use acacia_audio_core::AudioRenderState;

#[derive(Debug)]
pub struct RuntimeUpdate {
    pub generation: u64,
    pub receiver: Option<RuntimeReceiver<RuntimeAudioCommand>>,
    pub graph: Option<Box<BusGraph>>,
}

impl Drop for RuntimeUpdate {
    fn drop(&mut self) {
        if let Some(receiver) = &mut self.receiver {
            while let Ok(queued) = receiver.pop() {
                queued.command.report_retired(AudioRenderState::Stopped, 0);
            }
        }
    }
}

#[derive(Default)]
pub struct RuntimeMailbox(Mailbox<RuntimeUpdate>);

impl RuntimeMailbox {
    pub fn publish(&self, generation: u64, receiver: RuntimeReceiver<RuntimeAudioCommand>, graph: Box<BusGraph>) {
        self.0.put(Box::new(RuntimeUpdate {
            generation,
            receiver: Some(receiver),
            graph: Some(graph),
        }));
    }

    pub fn take(&self) -> Option<Box<RuntimeUpdate>> {
        self.0.take()
    }

    pub fn set_waker(&self, waker: std::task::Waker) {
        self.0.set_waker(waker);
    }
}
