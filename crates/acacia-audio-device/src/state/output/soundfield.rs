use crate::AudioState;
use acacia_audio_core::{AudioClip, AudioError, ChannelMixMatrix, SpeakerLayout, VoiceId};
use acacia_audio_mixer::channels::soundfield_order::invalid;
use acacia_audio_mixer::config::AudioConfigInternal;
use acacia_audio_mixer::{schema::output::AmbisonicOrder, state::options::PlayOptions};
use glam::Quat;
impl AudioState {
    /// Play an ACN/SN3D soundfield clip of `order`, decoded to the mix layout at
    /// `order` or at `AudioConfig::ambisonic_order`, whichever is lower. The voice
    /// owns its mix matrix, so `options` must leave `mix_matrix`,
    /// `ambisonic`, and `spatializer` unset. The field stays fixed to the
    /// listener until [`Self::rotate_soundfield`] turns it.
    pub fn play_soundfield(
        &mut self,
        clip: &AudioClip,
        order: AmbisonicOrder,
        options: &PlayOptions,
    ) -> Result<VoiceId, AudioError> {
        order.validate()?;
        if clip.channels != order.channel_count() {
            return Err(invalid("clip channels must match the ambisonic order"));
        }
        if options.mix_matrix.is_some()
            || options.ambisonic.is_some()
            || options.spatializer.is_some()
        {
            return Err(invalid(
                "soundfield playback owns channel decoding and cannot use a point spatializer or a custom mix matrix",
            ));
        }
        let decoder = self.soundfield_decoder(order, Quat::IDENTITY)?;
        self.play(
            clip,
            &PlayOptions {
                mix_matrix: Some(decoder),
                ..options.clone()
            },
        )
    }

    /// Turn a playing soundfield. The new decoder takes over at the next
    /// render without a ramp, so large steps are audible. It is built under the
    /// current cap, which is the only way a playing voice meets a changed one.
    pub fn rotate_soundfield(
        &mut self,
        voice: VoiceId,
        order: AmbisonicOrder,
        rotation: Quat,
    ) -> Result<(), AudioError> {
        let decoder = self.soundfield_decoder(order, rotation)?;
        self.set_voice_mix_matrix(voice, Some(&decoder))
    }

    /// The decoder of a field of `order` under the mix-wide cap. ACN puts lower
    /// orders first, so a capped field takes its leading channels and the rest
    /// stay as zero columns, which keeps the matrix as wide as the clip.
    fn soundfield_decoder(
        &self,
        order: AmbisonicOrder,
        rotation: Quat,
    ) -> Result<ChannelMixMatrix, AudioError> {
        order.validate()?;
        let decoded = AmbisonicOrder(order.0.min(self.runtime_config.ambisonic_order.0));
        let decoder = decoded.rotated_decoding_matrix(&self.soundfield_layout(), rotation)?;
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
        ChannelMixMatrix::new(
            order.channel_count(),
            decoder.output_channels() as u16,
            gains,
        )
    }

    fn soundfield_layout(&self) -> SpeakerLayout {
        self.mix_layout()
            .unwrap_or_else(|| self.runtime_config.resolved_mix_layout(2))
    }
}

#[cfg(test)]
#[path = "../../tests/output_soundfield_playback.rs"]
pub(crate) mod tests;

pub trait AudioStateInternal: Sized {
    /// The order `AudioConfig::ambisonic_order` holds soundfields to. A process
    /// runtime keeps the config it first opened with, and the cap only shapes the
    /// decoders built from now on, so it can follow the settings that replace it.
    fn set_soundfield_order_cap(&mut self, cap: AmbisonicOrder);
}

impl AudioStateInternal for AudioState {
    /// The order `AudioConfig::ambisonic_order` holds soundfields to. A process
    /// runtime keeps the config it first opened with, and the cap only shapes the
    /// decoders built from now on, so it can follow the settings that replace it.
    fn set_soundfield_order_cap(&mut self, cap: AmbisonicOrder) {
        self.runtime_config.ambisonic_order = cap;
    }
}
