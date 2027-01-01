//! The script handle of one playing sound, `AudioVoice`.

use acacia_audio_core::AudioVoiceId;

/// A handle to one playing sound, the Rust twin of C# `AudioVoice`.
///
/// [`Audio::play`](crate::Audio::play) and its siblings return it. The handle
/// is plain data: a script stores it in a field and copies it freely, and
/// every copy names the same voice. A field that starts without a voice is an
/// `Option<AudioVoice>`. Dropping the handle does nothing. Once the voice
/// ended, [`is_valid`](Self::is_valid) is false and the other calls answer an
/// error.
///
/// Declared-access scripts declare `call_read(AudioVoice)` for the calls that
/// take `&ScriptCtx` and `call_write(AudioVoice)` for the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AudioVoice {
    id: AudioVoiceId,
}

impl AudioVoice {
    /// The handle of voice `id`.
    pub(crate) const fn of(id: AudioVoiceId) -> Self {
        Self { id }
    }

    /// The runtime identifier of the voice.
    pub const fn id(&self) -> AudioVoiceId {
        self.id
    }
}

#[cfg(feature = "native-scripts")]
mod calls {
    use acacia_core::engine::ToGlam;
    use std::ops::Range;

    use acacia_audio_clock::{AudioEffect, AudioFade, AudioScheduledTime, AudioSendTap};
    use acacia_audio_core::{AudioChannelMixMatrix, AudioError, AudioVoiceId};
    use acacia_audio_mixer::state::options::AudioPlacement;
    use acacia_audio_pcm::recording::{AudioRecording, AudioRecordingOptions};
    use acacia_audio_pcm::{AudioPcmOptions, AudioPcmSubscription};
    use acacia_audio_spatial::geometry::{AudioGeometryOcclusion, AudioGeometryOcclusionState};
    use acacia_audio_spatial::spatial::cone::AudioCone;
    use acacia_audio_spatial::spatial::listeners::AudioListenerSelection;
    use acacia_audio_spatial::spatial::occlusion::AudioOcclusion;
    use acacia_audio_voice::voice::modulation::AudioModulation;
    use acacia_audio_voice::voice::monitor::AudioVoiceMonitor;
    use acacia_audio_voice::voice::source::AudioPlaybackState;
    use acacia_script_host::access::{CallAccess, layout_claim};
    use acacia_script_host::ctx::ScriptCtx;
    use acacia_script_host::registry::records::{CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE, LayoutClaim};

    use super::AudioVoice;
    use crate::engine::access::{read_audio, write_audio};
    use crate::handles::AudioBus;
    use crate::{Audio, AudioState};

    impl CallAccess for AudioVoice {
        const READ: &'static [LayoutClaim] = &[layout_claim::<Audio>("Audio", CLAIM_AXIS_RESOURCE_READ)];
        const WRITE: &'static [LayoutClaim] = &[layout_claim::<Audio>("Audio", CLAIM_AXIS_RESOURCE_WRITE)];
    }

    fn inactive() -> AudioError {
        AudioError::InvalidParameter {
            name: "voice",
            reason: "voice is not active",
        }
    }

    fn require_active(state: &AudioState, id: AudioVoiceId) -> Result<(), AudioError> {
        if state.voice_state(id) == AudioPlaybackState::Invalid {
            return Err(inactive());
        }
        Ok(())
    }

    impl AudioVoice {
        pub(in crate::handles) fn read<R>(
            &self,
            ctx: &ScriptCtx<'_>,
            read: impl FnOnce(&AudioState, AudioVoiceId) -> Result<R, AudioError>,
        ) -> Result<R, AudioError> {
            read_audio(ctx, |state| {
                require_active(state, self.id)?;
                read(state, self.id)
            })
        }

        pub(in crate::handles) fn write<R>(
            &self,
            ctx: &mut ScriptCtx<'_>,
            write: impl FnOnce(&mut AudioState, AudioVoiceId) -> Result<R, AudioError>,
        ) -> Result<R, AudioError> {
            write_audio(ctx, |state| {
                require_active(state, self.id)?;
                write(state, self.id)
            })
        }

        /// Current playback state: `Invalid` once the voice ended.
        pub fn state(&self, ctx: &ScriptCtx<'_>) -> Result<AudioPlaybackState, AudioError> {
            read_audio(ctx, |state| Ok(state.voice_state(self.id)))
        }

        /// Whether this handle still names a voice the audio runtime knows.
        pub fn is_valid(&self, ctx: &ScriptCtx<'_>) -> bool {
            self.state(ctx).is_ok_and(|state| state != AudioPlaybackState::Invalid)
        }

        /// Whether the voice is audible, or virtualized and may be audible again.
        pub fn is_playing(&self, ctx: &ScriptCtx<'_>) -> bool {
            self.state(ctx)
                .is_ok_and(|state| matches!(state, AudioPlaybackState::Playing | AudioPlaybackState::Virtualized))
        }

        /// Source position in seconds of PCM the output consumed, without the
        /// device latency. A voice that just ended answers its final position.
        pub fn position(&self, ctx: &ScriptCtx<'_>) -> Result<f64, AudioError> {
            Ok(self.get_monitor(ctx)?.position_seconds())
        }

        /// A monitor of this voice, which reads its position and markers
        /// without the script context.
        pub fn get_monitor(&self, ctx: &ScriptCtx<'_>) -> Result<AudioVoiceMonitor, AudioError> {
            read_audio(ctx, |state| state.voice_monitor(self.id).ok_or_else(inactive))
        }

        /// Stop this voice, fading out over `fade`.
        pub fn stop(&self, ctx: &mut ScriptCtx<'_>, fade: AudioFade) -> Result<(), AudioError> {
            self.write(ctx, |state, id| state.stop(id, fade))
        }

        /// Fade out at an absolute DSP sample or retained musical boundary.
        pub fn stop_at(
            &self,
            ctx: &mut ScriptCtx<'_>,
            time: AudioScheduledTime,
            fade: AudioFade,
        ) -> Result<(), AudioError> {
            self.write(ctx, |state, id| state.stop_at(id, time, fade))
        }

        /// Pause this voice.
        pub fn pause(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError> {
            self.write(ctx, |state, id| state.pause(id))
        }

        /// Resume this voice after a pause.
        pub fn resume(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError> {
            self.write(ctx, |state, id| state.resume(id))
        }

        /// Release the sustain loops and AHDSR modulators of this voice.
        pub fn key_off(&self, ctx: &mut ScriptCtx<'_>) -> Result<(), AudioError> {
            self.write(ctx, |state, id| state.key_off(id))
        }

        /// Linear volume of this voice.
        pub fn volume(&self, ctx: &ScriptCtx<'_>) -> Result<f32, AudioError> {
            self.read(ctx, |state, id| state.voice_volume(id).ok_or_else(inactive))
        }

        /// Set the linear volume at once (finite and non-negative).
        pub fn set_volume(&self, ctx: &mut ScriptCtx<'_>, volume: f32) -> Result<(), AudioError> {
            self.fade_volume_to(ctx, volume, AudioFade::IMMEDIATE)
        }

        /// Set the linear volume, reached over `fade`.
        pub fn fade_volume_to(&self, ctx: &mut ScriptCtx<'_>, volume: f32, fade: AudioFade) -> Result<(), AudioError> {
            self.write(ctx, |state, id| state.set_volume(id, volume, fade))
        }

        /// Coupled source speed and pitch multiplier.
        pub fn playback_rate(&self, ctx: &ScriptCtx<'_>) -> Result<f32, AudioError> {
            self.read(ctx, |state, id| state.voice_playback_rate(id).ok_or_else(inactive))
        }

        /// Change source speed and pitch together, clamped to 1/16..=4.
        /// [`set_tempo`](Self::set_tempo) and
        /// [`set_transpose_semitones`](Self::set_transpose_semitones) change
        /// them apart.
        pub fn set_playback_rate(&self, ctx: &mut ScriptCtx<'_>, playback_rate: f32) -> Result<(), AudioError> {
            self.write(ctx, |state, id| state.set_playback_rate(id, playback_rate))
        }

        /// Stereo pan, from -1 left to 1 right.
        pub fn pan(&self, ctx: &ScriptCtx<'_>) -> Result<f32, AudioError> {
            self.read(ctx, |state, id| state.voice_pan(id).ok_or_else(inactive))
        }

        /// Set the stereo pan, from -1 left to 1 right.
        pub fn set_pan(&self, ctx: &mut ScriptCtx<'_>, pan: f32) -> Result<(), AudioError> {
            self.write(ctx, |state, id| state.set_pan(id, pan))
        }

        /// How much of this voice the reverb zones it is in receive.
        pub fn reverb_level(&self, ctx: &ScriptCtx<'_>) -> Result<f32, AudioError> {
            self.read(ctx, |state, id| state.voice_reverb_level(id))
        }

        /// Set how much of this voice the reverb zones it is in receive
        /// (finite and non-negative).
        pub fn set_reverb_level(&self, ctx: &mut ScriptCtx<'_>, level: f32) -> Result<(), AudioError> {
            self.write(ctx, |state, id| state.set_reverb_level(id, level))
        }

        /// Move this voice to `seconds` from the start of its clip.
        pub fn seek(&self, ctx: &mut ScriptCtx<'_>, seconds: f32) -> Result<(), AudioError> {
            self.write(ctx, |state, id| state.seek(id, seconds))
        }

        /// The source frames this voice loops, or `None` for none.
        pub fn loop_region(&self, ctx: &ScriptCtx<'_>) -> Result<Option<Range<u64>>, AudioError> {
            self.read(ctx, |state, id| Ok(state.voice_loop_region(id)))
        }

        /// Loop `region` in source frames from now on. A region turns looping
        /// on; `None` turns it off.
        pub fn set_loop_region(&self, ctx: &mut ScriptCtx<'_>, region: Option<Range<u64>>) -> Result<(), AudioError> {
            self.write(ctx, |state, id| state.set_loop_region(id, region))
        }

        /// Whether this voice loops.
        pub fn looping(&self, ctx: &ScriptCtx<'_>) -> Result<bool, AudioError> {
            self.read(ctx, |state, id| Ok(state.voice_looping(id)))
        }

        /// Turn looping on or off, keeping the loop region.
        pub fn set_looping(&self, ctx: &mut ScriptCtx<'_>, looping: bool) -> Result<(), AudioError> {
            self.write(ctx, |state, id| state.set_looping(id, looping))
        }

        /// Place this voice in the world.
        pub fn set_placement(&self, ctx: &mut ScriptCtx<'_>, placement: AudioPlacement) -> Result<(), AudioError> {
            self.write(ctx, |state, id| state.set_placement(id, placement))
        }

        /// Turn the soundfield of `order` this voice plays, as
        /// [`Audio::play_soundfield`](crate::Audio::play_soundfield) started it.
        pub fn rotate_soundfield(
            &self,
            ctx: &mut ScriptCtx<'_>,
            order: acacia_audio_mixer::schema::output::AmbisonicOrder,
            rotation: acacia_core::Quaternion,
        ) -> Result<(), AudioError> {
            self.write(ctx, |state, id| state.rotate_soundfield(id, order, rotation.to_glam()))
        }

        /// Which listeners hear this voice.
        pub fn listeners(&self, ctx: &ScriptCtx<'_>) -> Result<AudioListenerSelection, AudioError> {
            self.read(ctx, |state, id| state.voice_listeners(id))
        }

        /// Choose which listeners hear this voice.
        pub fn set_listeners(
            &self,
            ctx: &mut ScriptCtx<'_>,
            selection: AudioListenerSelection,
        ) -> Result<(), AudioError> {
            self.write(ctx, |state, id| state.set_voice_listeners(id, selection))
        }

        /// Shape the voice by the direction it faces; `None` clears the cone.
        pub fn set_cone(&self, ctx: &mut ScriptCtx<'_>, cone: Option<AudioCone>) -> Result<(), AudioError> {
            self.write(ctx, |state, id| state.set_cone(id, cone))
        }

        /// Set the manual occlusion of this voice.
        pub fn set_occlusion(&self, ctx: &mut ScriptCtx<'_>, occlusion: AudioOcclusion) -> Result<(), AudioError> {
            self.write(ctx, |state, id| state.set_occlusion(id, occlusion))
        }

        /// The path filter of `listener`, or `None` when it has none.
        pub fn get_listener_occlusion(
            &self,
            ctx: &ScriptCtx<'_>,
            listener: usize,
        ) -> Result<Option<AudioOcclusion>, AudioError> {
            self.read(ctx, |state, id| state.voice_listener_occlusion(id, listener))
        }

        /// Add a path filter for `listener` to the manual occlusion; `None`
        /// clears it.
        pub fn set_listener_occlusion(
            &self,
            ctx: &mut ScriptCtx<'_>,
            listener: usize,
            occlusion: Option<AudioOcclusion>,
        ) -> Result<(), AudioError> {
            self.write(ctx, |state, id| state.set_listener_occlusion(id, listener, occlusion))
        }

        /// The physics queries of this voice and what they last found, or
        /// `None` when they are off.
        pub fn geometry_occlusion(
            &self,
            ctx: &ScriptCtx<'_>,
        ) -> Result<Option<AudioGeometryOcclusionState>, AudioError> {
            self.read(ctx, |state, id| state.voice_geometry_occlusion(id))
        }

        /// Turn on automatic physics queries, or clear their path filters
        /// with `None`.
        pub fn set_geometry_occlusion(
            &self,
            ctx: &mut ScriptCtx<'_>,
            options: Option<AudioGeometryOcclusion>,
        ) -> Result<(), AudioError> {
            self.write(ctx, |state, id| state.set_geometry_occlusion(id, options))
        }

        /// The gains from source channels to output channels, or `None` for
        /// the default mix.
        pub fn mix_matrix(&self, ctx: &ScriptCtx<'_>) -> Result<Option<AudioChannelMixMatrix>, AudioError> {
            self.read(ctx, |state, id| Ok(state.voice_mix_matrix(id)?.cloned()))
        }

        /// Set the gains from source channels to output channels; `None`
        /// restores the default mix.
        pub fn set_mix_matrix(
            &self,
            ctx: &mut ScriptCtx<'_>,
            matrix: Option<&AudioChannelMixMatrix>,
        ) -> Result<(), AudioError> {
            self.write(ctx, |state, id| state.set_voice_mix_matrix(id, matrix))
        }

        /// The level this voice sends to `target`, zero without such a send.
        pub fn get_send_level(
            &self,
            ctx: &ScriptCtx<'_>,
            target: AudioBus,
            tap: AudioSendTap,
        ) -> Result<f32, AudioError> {
            self.read(ctx, |state, id| state.send_level(id, target.id(), tap))
        }

        /// The modulator installed in `slot`, or `None` for an empty slot.
        pub fn get_modulator(&self, ctx: &ScriptCtx<'_>, slot: usize) -> Result<Option<AudioModulation>, AudioError> {
            self.read(ctx, |state, id| state.modulator_handle(id, slot))
        }

        /// How many effects this voice runs.
        pub fn effect_count(&self, ctx: &ScriptCtx<'_>) -> Result<usize, AudioError> {
            self.read(ctx, |state, id| state.effect_count(id))
        }

        /// The effect in `slot`.
        pub fn get_effect(&self, ctx: &ScriptCtx<'_>, slot: usize) -> Result<AudioEffect, AudioError> {
            self.read(ctx, |state, id| {
                state.effect_handle(id, slot).ok_or_else(crate::handles::effect::stale)
            })
        }

        /// The summed processing delay of the effects, in output frames.
        pub fn effect_latency_frames(&self, ctx: &ScriptCtx<'_>) -> Result<usize, AudioError> {
            self.read(ctx, |state, id| {
                state.voice_effect_latency_frames(id).ok_or_else(inactive)
            })
        }

        /// Record after voice effects, gain and spatialization, before bus
        /// routing.
        pub fn start_recording(
            &self,
            ctx: &mut ScriptCtx<'_>,
            options: AudioRecordingOptions,
        ) -> Result<AudioRecording, AudioError> {
            self.write(ctx, |state, id| state.start_voice_recording(id, options))
        }

        /// Subscribe after voice effects, gain and spatialization, before bus
        /// routing and latency compensation. A paused voice produces no
        /// frames.
        pub fn subscribe_pcm(
            &self,
            ctx: &mut ScriptCtx<'_>,
            options: AudioPcmOptions,
        ) -> Result<AudioPcmSubscription, AudioError> {
            self.write(ctx, |state, id| state.subscribe_pcm(id, options))
        }
    }
}
