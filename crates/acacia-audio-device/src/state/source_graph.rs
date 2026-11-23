use super::AudioState;
use acacia_audio_core::{AudioError, VoiceId};
use acacia_audio_mixer::source_graph::GraphValue;
use acacia_audio_mixer::source_graph::runtime::GraphRendererControlInternal;
use acacia_audio_mixer::source_graph::runtime::replacement::GraphReplacementInternal;

impl AudioState {
    /// Prepare a fresh graph away from the callback and crossfade at an output
    /// clock sample (zero/past means the next rendered sample). Channels and
    /// sample rate must match. The voice retains routing, spatialization and
    /// effects. Subsequent graph controls target the replacement; rejection
    /// restores access to the old graph. One replacement may drain at a time.
    pub fn replace_graph(
        &mut self,
        voice: VoiceId,
        graph: &acacia_audio_mixer::source_graph::SourceGraph,
        at: u64,
        fade: acacia_audio_mixer::voice::fade::Fade,
    ) -> Result<(), AudioError> {
        self.replace_graph_edit(voice, None, graph, at, fade)
    }

    pub fn graph_replacement_state(
        &self,
        voice: VoiceId,
    ) -> Result<acacia_audio_mixer::source_graph::GraphReplacementState, AudioError> {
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
        voice: VoiceId,
        name: &str,
        value: GraphValue,
        at: u64,
    ) -> Result<(), AudioError> {
        self.graph_control(voice)?.send(None, name, Some(value), at)
    }

    /// Pulse a trigger input at an output-clock sample. At most one pulse per
    /// input per sample is represented; same-sample pulses coalesce.
    pub fn trigger_graph(&mut self, voice: VoiceId, name: &str, at: u64) -> Result<(), AudioError> {
        self.graph_control(voice)?.send(None, name, None, at)
    }

    fn graph_control(
        &mut self,
        voice: VoiceId,
    ) -> Result<
        &mut acacia_audio_mixer::source_graph::runtime::replacement_control::VoiceGraphControl,
        AudioError,
    > {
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

pub trait AudioStateInternal: Sized {
    fn check_graph_replacement(&mut self, voice: VoiceId, identity: u64) -> Result<(), AudioError>;

    fn replace_graph_edit(
        &mut self,
        voice: VoiceId,
        identity: Option<u64>,
        graph: &acacia_audio_mixer::source_graph::SourceGraph,
        at: u64,
        fade: acacia_audio_mixer::voice::fade::Fade,
    ) -> Result<(), AudioError>;

    fn send_graph_edit(
        &mut self,
        voice: VoiceId,
        graph_id: u64,
        name: &str,
        value: Option<GraphValue>,
        at: u64,
    ) -> Result<(), AudioError>;
}

impl AudioStateInternal for AudioState {
    fn check_graph_replacement(&mut self, voice: VoiceId, identity: u64) -> Result<(), AudioError> {
        self.graph_control(voice)?.can_replace(Some(identity))
    }

    fn replace_graph_edit(
        &mut self,
        voice: VoiceId,
        identity: Option<u64>,
        graph: &acacia_audio_mixer::source_graph::SourceGraph,
        at: u64,
        fade: acacia_audio_mixer::voice::fade::Fade,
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
            != Some(acacia_audio_mixer::source_graph::GraphSignal::Audio {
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
        let replacement =
            acacia_audio_mixer::source_graph::runtime::replacement::GraphReplacement::new(
                renderer, at, fade,
            )?;
        let status = replacement.status_handle();
        self.try_send(
            acacia_audio_mixer::command::AudioCommand::ReplaceSourceGraph {
                voice_id: voice,
                replacement,
            },
        )
        .map_err(|_| AudioError::CommandQueueFull)?;
        self.tracked_voices
            .get_mut(&voice)
            .and_then(|voice| voice.graph.as_mut())
            .expect("tracked graph")
            .accept(control, status);
        Ok(())
    }

    fn send_graph_edit(
        &mut self,
        voice: VoiceId,
        graph_id: u64,
        name: &str,
        value: Option<GraphValue>,
        at: u64,
    ) -> Result<(), AudioError> {
        self.graph_control(voice)?
            .send(Some(graph_id), name, value, at)
    }
}
