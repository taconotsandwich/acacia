//! Soundfields above first order: real ACN/SN3D harmonics, an all-round decoder
//! over the speaker panner, and playback through a voice mix matrix.

use glam::{DVec3, Quat, Vec3};

use crate::channels::ambisonics::normalize_rotation;
use crate::spatial::speakers::SpeakerPanner;
use crate::{
    AmbisonicFormat, AmbisonicOrder, AudioClip, AudioError, AudioMemory, AudioState,
    ChannelMixMatrix, PlayOptions, Speaker, SpeakerLayout, VoiceId,
};

/// Virtual speakers of the all-round decoder, enough to resolve fifth order.
const VIRTUAL_SPEAKERS: usize = 1024;
/// The largest angle the max-rE weights keep, in degrees, for order N it is
/// divided by N + 1.51 (Zotter and Frank, 2012).
const MAX_ENERGY_ANGLE: f64 = 137.9;

impl AmbisonicOrder {
    /// Encode mono PCM at a finite, nonzero direction in the Ambisonics axes:
    /// X forward, Y left, Z up. Channels are ACN with SN3D normalization.
    pub fn encoding_matrix(self, direction: Vec3) -> Result<ChannelMixMatrix, AudioError> {
        self.validate()?;
        if self.0 == 1 {
            return AmbisonicFormat::Ambix.encoding_matrix(direction);
        }
        let direction = direction
            .is_finite()
            .then(|| direction.as_dvec3().try_normalize())
            .flatten()
            .ok_or_else(|| invalid("encoding direction must be finite and nonzero"))?;
        let mut basis = vec![0.0; usize::from(self.channel_count())];
        harmonics(usize::from(self.0), direction, &mut basis);
        ChannelMixMatrix::new(
            1,
            self.channel_count(),
            basis.into_iter().map(|gain| gain as f32).collect(),
        )
    }

    /// Decode an ACN/SN3D soundfield to named speakers. First order is exactly
    /// [`AmbisonicFormat::decoding_matrix`]. Higher orders sample the field at
    /// virtual speakers with max-rE weights and pan those over the layout, at
    /// the mean energy of the first-order decoder, so raising the order keeps
    /// the level. A single full-range speaker uses W. LFE remains silent.
    pub fn decoding_matrix(self, layout: &SpeakerLayout) -> Result<ChannelMixMatrix, AudioError> {
        self.rotated_decoding_matrix(layout, Quat::IDENTITY)
    }

    /// Decode with the soundfield actively rotated in the Ambisonics axes.
    pub fn rotated_decoding_matrix(
        self,
        layout: &SpeakerLayout,
        rotation: Quat,
    ) -> Result<ChannelMixMatrix, AudioError> {
        self.validate()?;
        let rotation = normalize_rotation(rotation)?;
        let first = AmbisonicFormat::Ambix.decoding_matrix(layout)?;
        if self.0 == 1 {
            return rotate_first_order(&first, rotation);
        }
        let speakers = layout
            .speakers()
            .ok_or_else(|| invalid("ambisonic decoding requires named speaker positions"))?;
        let channels = usize::from(self.channel_count());
        let full_range = speakers
            .iter()
            .filter(|speaker| **speaker != Speaker::LowFrequency)
            .count();
        let gains = if full_range == 1 {
            omnidirectional(&first, channels)
        } else {
            all_round(usize::from(self.0), layout, rotation, first.gains())?
        };
        ChannelMixMatrix::new(self.channel_count(), speakers.len() as u16, gains)
    }
}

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

    /// The order `AudioConfig::ambisonic_order` holds soundfields to. A process
    /// runtime keeps the config it first opened with, and the cap only shapes the
    /// decoders built from now on, so it can follow the settings that replace it.
    pub(crate) fn set_soundfield_order_cap(&mut self, cap: AmbisonicOrder) {
        self.runtime_config.ambisonic_order = cap;
    }

    fn soundfield_layout(&self) -> SpeakerLayout {
        self.mix_layout()
            .unwrap_or_else(|| self.runtime_config.resolved_mix_layout(2))
    }
}

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "ambisonic soundfield",
        reason,
    }
}

/// Real spherical harmonics of a unit direction, written at their ACN index
/// l * l + l + m. Each is a polynomial in the direction, so the poles are not
/// special: the Legendre recurrence runs on P_l^m(z) / (1 - z * z)^(m / 2), and
/// cos(m * azimuth) and sin(m * azimuth) come with the same factor from
/// (x + i * y)^m. There is no Condon-Shortley phase.
pub(super) fn harmonics(order: usize, direction: DVec3, output: &mut [f64]) {
    let (mut cosine, mut sine, mut diagonal) = (1.0, 0.0, 1.0);
    for m in 0..=order {
        let (mut previous, mut current) = (0.0, diagonal);
        for l in m..=order {
            let scale = normalization(l, m) * current;
            output[l * l + l + m] = scale * cosine;
            if m > 0 {
                output[l * l + l - m] = scale * sine;
            }
            let next = ((2 * l + 1) as f64 * direction.z * current - (l + m) as f64 * previous)
                / (l + 1 - m) as f64;
            previous = current;
            current = next;
        }
        diagonal *= (2 * m + 1) as f64;
        (cosine, sine) = (
            cosine * direction.x - sine * direction.y,
            sine * direction.x + cosine * direction.y,
        );
    }
}

/// SN3D: sqrt((2 - delta_m0) * (l - m)! / (l + m)!).
fn normalization(l: usize, m: usize) -> f64 {
    let ratio = ((l - m + 1)..=(l + m)).fold(1.0, |ratio, factor| ratio / factor as f64);
    if m == 0 {
        ratio.sqrt()
    } else {
        (2.0 * ratio).sqrt()
    }
}

/// The band l of an ACN channel.
fn band(channel: usize) -> usize {
    (channel as f64).sqrt() as usize
}

/// Legendre polynomials at the max-rE angle, one weight per band.
fn max_energy_weights(order: usize) -> Vec<f64> {
    let x = (MAX_ENERGY_ANGLE / (order as f64 + 1.51))
        .to_radians()
        .cos();
    let mut weights = vec![1.0, x];
    for l in 1..order {
        let next =
            ((2 * l + 1) as f64 * x * weights[l] - l as f64 * weights[l - 1]) / (l + 1) as f64;
        weights.push(next);
    }
    weights
}

/// A Fibonacci lattice, near uniform over the sphere for any count.
fn virtual_speaker(index: usize) -> DVec3 {
    let golden_angle = std::f64::consts::PI * (3.0 - 5.0_f64.sqrt());
    let z = 1.0 - (2 * index + 1) as f64 / VIRTUAL_SPEAKERS as f64;
    let radius = (1.0 - z * z).sqrt();
    let (sine, cosine) = (golden_angle * index as f64).sin_cos();
    DVec3::new(radius * cosine, radius * sine, z)
}

fn all_round(
    order: usize,
    layout: &SpeakerLayout,
    rotation: Quat,
    first_order: &[f32],
) -> Result<Vec<f32>, AudioError> {
    let channels = (order + 1) * (order + 1);
    let outputs = layout.channels();
    let panner = SpeakerPanner::new(layout, &AudioMemory::default())?;
    let weights = max_energy_weights(order);
    let scale: Vec<f64> = (0..channels)
        .map(|channel| (2 * band(channel) + 1) as f64 * weights[band(channel)])
        .collect();
    let mut basis = vec![0.0; channels];
    let mut gains = vec![0.0_f64; outputs * channels];
    for index in 0..VIRTUAL_SPEAKERS {
        let direction = virtual_speaker(index);
        harmonics(order, direction, &mut basis);
        let turned = rotation * direction.as_vec3();
        let panned = panner.gains(Vec3::new(-turned.y, turned.z, turned.x));
        for (row, pan) in panned.into_iter().take(outputs).enumerate() {
            if pan != 0.0 {
                for channel in 0..channels {
                    gains[row * channels + channel] +=
                        f64::from(pan) * scale[channel] * basis[channel];
                }
            }
        }
    }
    let target = mean_energy(first_order.iter().map(|gain| f64::from(*gain)), 4);
    let level = (target / mean_energy(gains.iter().copied(), channels)).sqrt();
    Ok(gains
        .into_iter()
        .map(|gain| (gain * level) as f32)
        .collect())
}

/// Speaker energy averaged over all plane-wave directions. In SN3D a band l
/// harmonic has mean square 1 / (2 * l + 1), and harmonics are orthogonal.
fn mean_energy(gains: impl Iterator<Item = f64>, channels: usize) -> f64 {
    gains
        .enumerate()
        .map(|(index, gain)| gain * gain / (2 * band(index % channels) + 1) as f64)
        .sum()
}

/// A single full-range speaker has no direction to keep.
fn omnidirectional(first: &ChannelMixMatrix, channels: usize) -> Vec<f32> {
    let mut gains = vec![0.0; first.output_channels() * channels];
    for (row, frame) in gains.chunks_exact_mut(channels).enumerate() {
        frame[0] = first.gains()[row * first.input_channels()];
    }
    gains
}

fn rotate_first_order(
    decoder: &ChannelMixMatrix,
    rotation: Quat,
) -> Result<ChannelMixMatrix, AudioError> {
    let turn = AmbisonicFormat::Ambix.rotation_matrix(rotation)?;
    let mut gains = vec![0.0; decoder.gains().len()];
    for (speaker, row) in decoder
        .gains()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(gains.as_chunks_mut::<4>().0)
    {
        for (column, gain) in row.iter_mut().enumerate() {
            *gain = (0..4)
                .map(|inner| speaker[inner] * turn.gains()[inner * 4 + column])
                .sum();
        }
    }
    ChannelMixMatrix::new(4, decoder.output_channels() as u16, gains)
}

#[cfg(test)]
#[path = "../../tests/output_soundfield.rs"]
mod tests;
