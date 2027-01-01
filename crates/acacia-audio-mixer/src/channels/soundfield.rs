use acacia_audio_core::AmbisonicFormatInternal;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioAmbisonicFormat, AudioChannelMixMatrix, AudioError, AudioSpeakerLayout};
use acacia_audio_spatial::{
    AudioAmbisonicOptions, AudioAmbisonicSpace, AudioListenerSelection, ListenerSet, PreparedSpatialParams,
};
use acacia_core::engine::ToGlam;
use glam::{Mat3, Quat, Vec3};

#[path = "soundfield_paths.rs"]
#[cfg(feature = "test-support")]
pub mod paths;
#[path = "soundfield_paths.rs"]
#[cfg(not(feature = "test-support"))]
mod paths;

#[derive(Debug)]
pub struct PreparedAmbisonic {
    pub options: AudioAmbisonicOptions,
    pub source_rotation: Quat,
    decoder: AudioChannelMixMatrix,
    matrix: AudioChannelMixMatrix,
    pub gain: f32,
    filter: acacia_audio_spatial::spatial::occlusion::OcclusionFilter,
    paths: paths::SoundfieldPaths,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

impl PreparedAmbisonic {
    pub fn new(
        options: AudioAmbisonicOptions,
        output: &AudioSpeakerLayout,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Box<Self>, AudioError> {
        let options = acacia_audio_spatial::engine::normalized_ambisonic_options(options)?;
        let matrix_bytes = (2 * output.channels() * 4 + 16) * size_of::<f32>();
        let storage = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            (size_of::<Self>() + matrix_bytes) as u64,
        )?;
        Ok(Box::new(Self {
            options,
            source_rotation: Quat::IDENTITY,
            decoder: AudioAmbisonicFormat::Ambix.decoding_matrix(output)?,
            matrix: AudioChannelMixMatrix::new(4, output.channels() as u16, vec![0.0; output.channels() * 4])?,
            gain: 0.0,
            filter: Default::default(),
            paths: paths::SoundfieldPaths::new()?,
            _storage: storage,
        }))
    }

    pub(crate) fn output_channels(&self) -> usize {
        self.decoder.output_channels()
    }
    pub(crate) fn matrix(&self) -> &AudioChannelMixMatrix {
        if self.paths.enabled {
            &self.paths.identity
        } else {
            &self.matrix
        }
    }

    pub(crate) fn configure_occlusion(
        &mut self,
        params: &[Option<acacia_audio_spatial::AudioOcclusion>; acacia_audio_spatial::MAX_LISTENERS],
        rate: u32,
    ) {
        self.paths.configure(params, rate);
    }

    pub(crate) fn requires_path_decode(&self) -> bool {
        self.paths.enabled
    }

    pub(crate) fn decode_paths(&mut self, input: &[f32], output: &mut Vec<f32>) {
        self.paths.decode(input, output, self.decoder.output_channels());
    }

    pub(crate) fn configure(
        &mut self,
        listeners: &ListenerSet,
        selection: AudioListenerSelection,
        spatial: Option<&PreparedSpatialParams>,
    ) {
        let selected = listeners.select(selection, spatial.map_or(Vec3::ZERO, |spatial| spatial.position));
        self.paths
            .select(selected.iter().fold(0, |mask, (index, _, _)| mask | (1 << index)));
        let contribution = |listener: &acacia_audio_spatial::AudioListener, weight: f32| {
            f64::from(weight)
                * f64::from(listener.volume)
                * f64::from(spatial.map_or(1.0, |spatial| {
                    acacia_audio_spatial::spatial::listeners::listener_gain(listener, spatial)
                }))
        };
        let total: f64 = selected
            .iter()
            .map(|(_, listener, weight)| contribution(listener, weight))
            .sum();
        self.gain = total.min(f64::from(f32::MAX)) as f32;
        let basis = Mat3::from_cols(Vec3::Z, Vec3::X, Vec3::Y);
        let orientation = if self.options.space == AudioAmbisonicSpace::World {
            self.source_rotation * self.options.rotation.to_glam()
        } else {
            self.options.rotation.to_glam()
        };
        let source = Mat3::from_quat(orientation) * basis;
        let mut gains = [0.0f64; 18 * 4];
        for (index, listener, weight) in selected.iter() {
            let listener_basis = if self.options.space == AudioAmbisonicSpace::Listener {
                basis
            } else {
                let forward = listener.forward.to_glam().as_dvec3().normalize();
                let left = listener.up.to_glam().as_dvec3().cross(forward).normalize();
                let up = forward.cross(left);
                Mat3::from_cols(forward.as_vec3(), left.as_vec3(), up.as_vec3())
            };
            let rotation = listener_basis.transpose() * source;
            let gain = if total == 0.0 {
                0.0
            } else {
                contribution(listener, weight) / total
            };
            for column in 0..4 {
                let mut input = [0.0; 4];
                input[column] = 1.0;
                let (w, direction) = self.options.format.components(input);
                let direction = rotation * direction;
                for (row, decoder) in self.decoder.gains().as_chunks::<4>().0.iter().enumerate() {
                    let value =
                        decoder[0] * w + decoder[1] * direction.y + decoder[2] * direction.z + decoder[3] * direction.x;
                    let value = gain * f64::from(value);
                    gains[row * 4 + column] += value;
                    self.paths.set_gain(index, row, column, value);
                }
            }
        }
        for (index, gain) in gains.iter().take(self.output_channels() * 4).enumerate() {
            self.matrix
                .set_gain(
                    index / 4,
                    index % 4,
                    gain.clamp(-f64::from(f32::MAX), f64::from(f32::MAX)) as f32,
                )
                .expect("prepared ambisonic matrix shape and finite gains");
        }
    }

    pub fn filter(&mut self, samples: &mut [f32], channels: usize, rate: u32, spatial: Option<&PreparedSpatialParams>) {
        self.filter
            .configure(spatial.map_or(Default::default(), |spatial| spatial.occlusion), rate);
        for frame in samples.chunks_exact_mut(channels) {
            for (channel, sample) in frame.iter_mut().enumerate() {
                *sample = self.filter.process(*sample, channel) * self.gain;
            }
        }
    }
    pub(crate) fn reset(&mut self) {
        self.filter.reset();
        self.paths.reset();
    }
}

#[cfg(test)]
#[path = "../tests/ambisonic_routing.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/ambisonic_memory.rs"]
mod memory_tests;

pub trait PreparedAmbisonicControlInternal {
    fn options(&self) -> AudioAmbisonicOptions;
    fn set_source_rotation(&mut self, rotation: Quat);
}
impl PreparedAmbisonicControlInternal for PreparedAmbisonic {
    fn options(&self) -> AudioAmbisonicOptions {
        self.options
    }
    fn set_source_rotation(&mut self, rotation: Quat) {
        self.source_rotation = rotation;
    }
}
