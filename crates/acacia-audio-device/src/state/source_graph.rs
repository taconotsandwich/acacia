use super::AudioState;
use acacia_audio_core::engine::Validate;
use acacia_audio_core::{AudioError, AudioVoiceId};
use acacia_audio_source_graph::AudioGraphValue;
use acacia_audio_source_graph::engine::GraphRendererControlInternal;
use acacia_audio_source_graph::engine::replacement::GraphReplacementInternal;

impl AudioState {
    /// Prepare a fresh graph away from the callback and crossfade at an output
    /// clock sample (zero/past means the next rendered sample). Channels and
    /// sample rate must match. The voice retains routing, spatialization and
    /// effects. Subsequent graph controls target the replacement; rejection
    /// restores access to the old graph. One replacement may drain at a time.
    pub fn replace_graph(
        &mut self,
        voice: AudioVoiceId,
        graph: &acacia_audio_source_graph::AudioSourceGraph,
        at: u64,
        fade: acacia_audio_clock::AudioFade,
    ) -> Result<(), AudioError> {
        self.replace_graph_edit(voice, None, graph, at, fade)
    }

    pub fn graph_replacement_state(
        &self,
        voice: AudioVoiceId,
    ) -> Result<acacia_audio_source_graph::AudioGraphReplacementState, AudioError> {
        self.tracked(voice)?
            .graph
            .as_ref()
            .map(|control| control.state())
            .ok_or(AudioError::InvalidParameter {
                name: "voice",
                reason: "is not a source graph",
            })
    }

    /// Set a typed graph input at an output-clock sample. A past timestamp is
    /// applied on the next rendered sample. Voice pause holds queued controls;
    /// on resume overdue values apply in timestamp order and triggers on the
    /// same sample coalesce. Equal timestamps retain submission order.
    pub fn set_graph_value(
        &mut self,
        voice: AudioVoiceId,
        name: &str,
        value: AudioGraphValue,
        at: u64,
    ) -> Result<(), AudioError> {
        self.graph_control(voice)?.send(None, name, Some(value), at)
    }

    /// Pulse a trigger input at an output-clock sample. At most one pulse per
    /// input per sample is represented; same-sample pulses coalesce.
    pub fn trigger_graph(&mut self, voice: AudioVoiceId, name: &str, at: u64) -> Result<(), AudioError> {
        self.graph_control(voice)?.send(None, name, None, at)
    }

    fn graph_control(
        &mut self,
        voice: AudioVoiceId,
    ) -> Result<&mut acacia_audio_source_graph::engine::replacement_control::VoiceGraphControl, AudioError> {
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

impl AudioState {
    pub(crate) fn check_graph_replacement(&mut self, voice: AudioVoiceId, identity: u64) -> Result<(), AudioError> {
        self.graph_control(voice)?.can_replace(Some(identity))
    }

    pub(crate) fn replace_graph_edit(
        &mut self,
        voice: AudioVoiceId,
        identity: Option<u64>,
        graph: &acacia_audio_source_graph::AudioSourceGraph,
        at: u64,
        fade: acacia_audio_clock::AudioFade,
    ) -> Result<(), AudioError> {
        fade.validate()?;
        if graph.sample_rate() != self.clock.sample_rate() {
            return Err(AudioError::InvalidParameter {
                name: "graph",
                reason: "sample rate differs from the mixer",
            });
        }
        let control = self.graph_control(voice)?;
        control.can_replace(identity)?;
        let channels = graph
            .layout()
            .outputs
            .iter()
            .find(|pin| pin.name == "audio")
            .map(|pin| pin.signal);
        if channels
            != Some(acacia_audio_source_graph::AudioGraphSignal::Audio {
                channels: control.channels as u16,
            })
        {
            return Err(AudioError::InvalidParameter {
                name: "graph",
                reason: "replacement channel count differs from the voice",
            });
        }
        let mut renderer = self.prepare_graph(graph)?;
        let control = renderer.take_control().expect("prepared graph control");
        let replacement = acacia_audio_source_graph::engine::replacement::GraphReplacement::new(renderer, at, fade)?;
        let status = replacement.status_handle();
        self.try_send(acacia_audio_mixer::command::AudioCommand::ReplaceSourceGraph {
            voice_id: voice,
            replacement,
        })
        .map_err(|_| AudioError::CommandQueueFull)?;
        self.tracked_voices
            .get_mut(&voice)
            .and_then(|voice| voice.graph.as_mut())
            .expect("tracked graph")
            .accept(control, status);
        Ok(())
    }

    pub(crate) fn send_graph_edit(
        &mut self,
        voice: AudioVoiceId,
        graph_id: u64,
        name: &str,
        value: Option<AudioGraphValue>,
        at: u64,
    ) -> Result<(), AudioError> {
        self.graph_control(voice)?.send(Some(graph_id), name, value, at)
    }
}
