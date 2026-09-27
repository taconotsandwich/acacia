use super::AudioState;
use crate::{AudioError, GraphValue, VoiceId};

impl AudioState {
    /// Set a typed graph input at an output-clock sample. A past timestamp is
    /// applied on the next rendered sample. Voice pause holds queued controls;
    /// on resume overdue values apply in timestamp order and triggers on the
    /// same sample coalesce. Equal timestamps retain submission order.
    pub fn set_graph_value(
        &mut self,
        voice: VoiceId,
        name: &str,
        value: GraphValue,
        at: u64,
    ) -> Result<(), AudioError> {
        self.graph_control(voice)?.send(name, Some(value), at)
    }

    /// Pulse a trigger input at an output-clock sample. At most one pulse per
    /// input per sample is represented; same-sample pulses coalesce.
    pub fn trigger_graph(&mut self, voice: VoiceId, name: &str, at: u64) -> Result<(), AudioError> {
        self.graph_control(voice)?.send(name, None, at)
    }

    fn graph_control(
        &mut self,
        voice: VoiceId,
    ) -> Result<&mut crate::source_graph::runtime::controls::GraphControl, AudioError> {
        if self.tracked(voice)?.monitor.read().state.is_terminal() {
            return Err(AudioError::NoVoiceSlot);
        }
        self.tracked_voices
            .get_mut(&voice)
            .and_then(|voice| voice.graph.as_mut())
            .ok_or(AudioError::InvalidParameter {
                name: "voice",
                reason: "is not a source graph",
            })
    }
}
