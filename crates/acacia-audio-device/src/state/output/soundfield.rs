use crate::AudioState;
use acacia_audio_core::{AudioChannelMixMatrix, AudioClip, AudioError, AudioSpeakerLayout, AudioVoiceId};
use acacia_audio_mixer::channels::soundfield_order::invalid;
use acacia_audio_mixer::config::AudioConfigInternal;
use acacia_audio_mixer::{schema::output::AmbisonicOrder, state::options::AudioPlayOptions};
use acacia_core::engine::ToScript;
use glam::Quat;
impl AudioState {
    /// Play an ACN/SN3D soundfield clip of `order`, decoded to the mix layout at
    /// `order` or at `AudioMixerSettings::ambisonic_order`, whichever is lower. The voice
    /// owns its mix matrix, so `options` must leave `mix_matrix`,
    /// `ambisonic`, and `spatializer` unset. The field stays fixed to the
    /// listener until [`Self::rotate_soundfield`] turns it.
    pub fn play_soundfield(
        &mut self,
        clip: &AudioClip,
        order: AmbisonicOrder,
        options: &impl acacia_audio_mixer_control::preset::PlayPresetOptions,
    ) -> Result<AudioVoiceId, AudioError> {
        let base = options.borrow();
        order.validate()?;
        if clip.channels != order.channel_count() {
            return Err(invalid("clip channels must match the ambisonic order"));
        }
        if base.mix_matrix.is_some() || base.ambisonic.is_some() || base.spatializer.is_some() {
            return Err(invalid(
                "soundfield playback owns channel decoding and cannot use a point spatializer or a custom mix matrix",
            ));
        }
        let decoder = self.soundfield_decoder(order, Quat::IDENTITY)?;
        let decoded = AudioPlayOptions {
            mix_matrix: Some(decoder),
            ..base.clone()
        };
        self.play(
            clip,
            &crate::source_graph::BorrowedPlayPreset {
                options: &decoded,
                preset: options.preset(),
            },
        )
    }

    /// Turn a playing soundfield. The new decoder takes over at the next
    /// render without a ramp, so large steps are audible. It is built under the
    /// current cap, which is the only way a playing voice meets a changed one.
    pub fn rotate_soundfield(
        &mut self,
        voice: AudioVoiceId,
        order: AmbisonicOrder,
        rotation: Quat,
    ) -> Result<(), AudioError> {
        let decoder = self.soundfield_decoder(order, rotation)?;
        self.set_voice_mix_matrix(voice, Some(&decoder))
    }

    /// The decoder of a field of `order` under the mix-wide cap. ACN puts lower
    /// orders first, so a capped field takes its leading channels and the rest
    /// stay as zero columns, which keeps the matrix as wide as the clip.
    fn soundfield_decoder(&self, order: AmbisonicOrder, rotation: Quat) -> Result<AudioChannelMixMatrix, AudioError> {
        order.validate()?;
        let decoded = AmbisonicOrder(order.0.min(self.runtime_config.ambisonic_order.0));
        let decoder = decoded.rotated_decoding_matrix(&self.soundfield_layout(), rotation.to_script())?;
        if decoded == order {
            return Ok(decoder);
        }
        let inputs = decoder.input_channels();
        let channels = usize::from(order.channel_count());
        let mut gains = Vec::with_capacity(decoder.output_channels() * channels);
        for row in decoder.gains().chunks_exact(inputs) {
            gains.extend_from_slice(row);
            gains.resize(gains.len() + channels - inputs, 0.0);
        }
        AudioChannelMixMatrix::new(order.channel_count(), decoder.output_channels() as u16, gains)
    }

    fn soundfield_layout(&self) -> AudioSpeakerLayout {
        self.mix_layout()
            .unwrap_or_else(|| self.runtime_config.resolved_mix_layout(2))
    }
}

#[cfg(test)]
#[path = "../../tests/output_soundfield_playback.rs"]
pub(crate) mod tests;

impl AudioState {
    /// The order `AudioMixerSettings::ambisonic_order` holds soundfields to. A process
    /// runtime keeps the config it first opened with, and the cap only shapes the
    /// decoders built from now on, so it can follow the settings that replace it.
    pub(crate) fn set_soundfield_order_cap(&mut self, cap: AmbisonicOrder) {
        self.runtime_config.ambisonic_order = cap;
    }
}
