//! The [`AudioVoice`] calls that belong to one kind of source: a clip's
//! transport and time stretch, an oscillator, a grain generator, a MIDI
//! sampler, a source graph or an ambisonic bed. A voice of another kind
//! refuses them.

use acacia_audio_clock::{AudioFade, AudioScheduledTime};
use acacia_audio_core::AudioError;
use acacia_audio_midi::message::MidiMessage;
use acacia_audio_midi::sampler::MidiSamplerOptions;
use acacia_audio_source_graph::{AudioGraphReplacementState, AudioGraphValue, AudioSourceGraph};
use acacia_audio_spatial::AudioAmbisonicOptions;
use acacia_audio_voice::voice::granular::{AudioGranularOptions, AudioGranularStatus};
use acacia_audio_voice::voice::oscillator::AudioOscillatorOptions;
use acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions;
use acacia_core::Quaternion;
use acacia_core::engine::ToGlam;
use acacia_script_host::ctx::ScriptCtx;

use super::AudioVoice;

impl AudioVoice {
    /// The settings of a live oscillator.
    pub fn oscillator(&self, ctx: &ScriptCtx<'_>) -> Result<AudioOscillatorOptions, AudioError> {
        self.read(ctx, |state, id| state.oscillator(id))
    }

    /// Retune a live oscillator, preserving its phase.
    pub fn set_oscillator(
        &self,
        ctx: &mut ScriptCtx<'_>,
        oscillator: AudioOscillatorOptions,
    ) -> Result<(), AudioError> {
        self.write(ctx, |state, id| state.set_oscillator(id, oscillator))
    }

    /// Set the oscillator phase in `[0, 1)` cycles at the next command
    /// boundary. Scheduled and paused voices keep it until rendering resumes.
    pub fn reset_oscillator_phase(&self, ctx: &mut ScriptCtx<'_>, phase: f64) -> Result<(), AudioError> {
        self.write(ctx, |state, id| state.reset_oscillator_phase(id, phase))
    }

    /// Last accepted grain configuration.
    pub fn granular(&self, ctx: &ScriptCtx<'_>) -> Result<AudioGranularOptions, AudioError> {
        self.read(ctx, |state, id| state.granular(id))
    }

    /// Change future grains without restarting active grains or the playhead.
    /// The pool capacity cannot change.
    pub fn set_granular(&self, ctx: &mut ScriptCtx<'_>, options: AudioGranularOptions) -> Result<(), AudioError> {
        self.write(ctx, |state, id| state.set_granular(id, options))
    }

    /// Source playhead and grain pool state from the last render block.
    pub fn granular_status(&self, ctx: &ScriptCtx<'_>) -> Result<AudioGranularStatus, AudioError> {
        self.read(ctx, |state, id| Ok(state.granular_monitor(id)?.read()))
    }

    /// Move future grain origins, interpolating over 0..=600 seconds.
    /// Existing grains finish normally.
    pub fn seek_granular(
        &self,
        ctx: &mut ScriptCtx<'_>,
        seconds: f64,
        interpolation_seconds: f32,
    ) -> Result<(), AudioError> {
        self.write(ctx, |state, id| state.seek_granular(id, seconds, interpolation_seconds))
    }

    /// The settings of a MIDI sampler.
    pub fn midi_sampler(&self, ctx: &ScriptCtx<'_>) -> Result<MidiSamplerOptions, AudioError> {
        self.read(ctx, |state, id| state.midi_sampler(id))
    }

    /// Whether the MIDI file this voice plays loops.
    pub fn midi_looping(&self, ctx: &ScriptCtx<'_>) -> Result<bool, AudioError> {
        Ok(self.midi_sampler(ctx)?.looping)
    }

    /// Loop the MIDI file this voice plays, or stop looping it.
    pub fn set_midi_looping(&self, ctx: &mut ScriptCtx<'_>, looping: bool) -> Result<(), AudioError> {
        self.write(ctx, |state, id| state.set_midi_looping(id, looping))
    }

    /// Queue a complete MIDI message at a DSP sample or musical position.
    pub fn send_midi(
        &self,
        ctx: &mut ScriptCtx<'_>,
        message: MidiMessage,
        at: impl Into<AudioScheduledTime>,
    ) -> Result<(), AudioError> {
        self.write(ctx, |state, id| state.send_midi(id, message, at))
    }

    /// Drop the queued live MIDI messages.
    pub fn clear_midi_messages(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError> {
        self.write(ctx, |state, id| state.clear_midi_messages(id))
    }

    /// Move the MIDI file to an output frame, with the notes and controllers
    /// that hold there.
    pub fn seek_midi(&self, ctx: &mut ScriptCtx<'_>, frame: u64) -> Result<(), AudioError> {
        self.write(ctx, |state, id| state.seek_midi(id, frame))
    }

    /// Crossfade to `graph` at a DSP sample; zero means the next rendered one.
    pub fn replace_graph(
        &self,
        ctx: &mut ScriptCtx<'_>,
        graph: &AudioSourceGraph,
        dsp_sample: u64,
        fade: AudioFade,
    ) -> Result<(), AudioError> {
        self.write(ctx, |state, id| state.replace_graph(id, graph, dsp_sample, fade))
    }

    /// How far the last graph replacement got.
    pub fn graph_replacement_state(&self, ctx: &ScriptCtx<'_>) -> Result<AudioGraphReplacementState, AudioError> {
        self.read(ctx, |state, id| state.graph_replacement_state(id))
    }

    /// Set a typed graph input at a DSP sample. An overdue value applies on
    /// the next rendered sample.
    pub fn set_graph_value(
        &self,
        ctx: &mut ScriptCtx<'_>,
        name: &str,
        value: AudioGraphValue,
        dsp_sample: u64,
    ) -> Result<(), AudioError> {
        self.write(ctx, |state, id| state.set_graph_value(id, name, value, dsp_sample))
    }

    /// Pulse a graph input at a DSP sample. Pulses of one input on the same
    /// sample coalesce.
    pub fn trigger_graph(&self, ctx: &mut ScriptCtx<'_>, name: &str, dsp_sample: u64) -> Result<(), AudioError> {
        self.write(ctx, |state, id| state.trigger_graph(id, name, dsp_sample))
    }

    /// Last accepted clip transport target, from zero (held) to one (normal).
    pub fn tape_speed(&self, ctx: &ScriptCtx<'_>) -> Result<f32, AudioError> {
        self.read(ctx, |state, id| state.tape_speed(id))
    }

    /// Ramp the clip's speed and source amplitude together to 0..=1. Zero
    /// holds the cursor, one restores the transport.
    pub fn set_tape_speed(&self, ctx: &mut ScriptCtx<'_>, speed: f32, ramp: AudioFade) -> Result<(), AudioError> {
        self.write(ctx, |state, id| state.set_tape_speed(id, speed, ramp))
    }

    /// Tempo, transposition and quality.
    pub fn time_stretch(&self, ctx: &ScriptCtx<'_>) -> Result<AudioTimeStretchOptions, AudioError> {
        self.read(ctx, |state, id| state.time_stretch(id))
    }

    /// Set tempo, transposition and quality. The quality is fixed while time
    /// stretch runs.
    pub fn set_time_stretch(
        &self,
        ctx: &mut ScriptCtx<'_>,
        options: AudioTimeStretchOptions,
    ) -> Result<(), AudioError> {
        self.write(ctx, |state, id| state.set_time_stretch(id, options))
    }

    /// Speed multiplier that keeps the pitch.
    pub fn tempo(&self, ctx: &ScriptCtx<'_>) -> Result<f32, AudioError> {
        Ok(self.time_stretch(ctx)?.tempo)
    }

    /// Set the speed multiplier that keeps the pitch, in 0.25..=4.
    pub fn set_tempo(&self, ctx: &mut ScriptCtx<'_>, tempo: f32) -> Result<(), AudioError> {
        self.write(ctx, |state, id| state.set_tempo(id, tempo))
    }

    /// Pitch change in semitones that keeps the speed.
    pub fn transpose_semitones(&self, ctx: &ScriptCtx<'_>) -> Result<f32, AudioError> {
        Ok(self.time_stretch(ctx)?.transpose_semitones)
    }

    /// Set the pitch change that keeps the speed, in -24..=24 semitones.
    pub fn set_transpose_semitones(&self, ctx: &mut ScriptCtx<'_>, semitones: f32) -> Result<(), AudioError> {
        self.write(ctx, |state, id| state.set_transpose_semitones(id, semitones))
    }

    /// Maximum source frames time stretch reads ahead. A buffered clip has no
    /// added output delay.
    pub fn time_stretch_lookahead_frames(&self, ctx: &ScriptCtx<'_>) -> Result<u32, AudioError> {
        self.read(ctx, |state, id| state.time_stretch_lookahead_frames(id))
    }

    /// The ambisonic format and rotation, or `None` for a voice that is not
    /// ambisonic.
    pub fn ambisonic(&self, ctx: &ScriptCtx<'_>) -> Result<Option<AudioAmbisonicOptions>, AudioError> {
        self.read(ctx, |state, id| state.voice_ambisonic_options(id))
    }

    /// The rotation of an ambisonic voice.
    pub fn ambisonic_rotation(&self, ctx: &ScriptCtx<'_>) -> Result<Quaternion, AudioError> {
        self.ambisonic(ctx)?
            .map(|options| options.rotation)
            .ok_or(AudioError::InvalidParameter {
                name: "voice",
                reason: "is not ambisonic",
            })
    }

    /// Turn an ambisonic voice.
    pub fn set_ambisonic_rotation(&self, ctx: &mut ScriptCtx<'_>, rotation: Quaternion) -> Result<(), AudioError> {
        self.write(ctx, |state, id| state.set_ambisonic_rotation(id, rotation.to_glam()))
    }
}
