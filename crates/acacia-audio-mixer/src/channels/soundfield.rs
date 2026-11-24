use acacia_audio_core::AmbisonicFormatInternal;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AmbisonicFormat, AudioError, ChannelMixMatrix, SpeakerLayout};
use acacia_audio_spatial::ListenerSelection;
use acacia_audio_spatial::ListenerSet;
use acacia_audio_spatial::PreparedSpatialParams;
use glam::{Mat3, Quat, Vec3};
use serde::{Deserialize, Serialize};

#[path = "soundfield_paths.rs"]
#[cfg(feature = "test-support")]
pub mod paths;
#[path = "soundfield_paths.rs"]
#[cfg(not(feature = "test-support"))]
mod paths;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum AmbisonicSpace {
    #[default]
    World,
    Listener,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AmbisonicOptions {
    pub format: AmbisonicFormat,
    /// Source orientation in Acacia coordinates: +Z forward, +Y up, +X left.
    /// World playback composes an attached entity's orientation with this offset.
    pub rotation: Quat,
    pub space: AmbisonicSpace,
}

impl Default for AmbisonicOptions {
    fn default() -> Self {
        Self {
            format: AmbisonicFormat::Ambix,
            rotation: Quat::IDENTITY,
            space: AmbisonicSpace::World,
        }
    }
}

impl AmbisonicOptions {
    pub fn validate(self) -> Result<Self, AudioError> {
        Ok(Self {
            rotation: acacia_audio_core::channels::ambisonics::normalize_rotation(self.rotation)?,
            ..self
        })
    }
}

#[derive(Debug)]
pub struct PreparedAmbisonic {
    pub(crate) options: AmbisonicOptions,
    #[cfg(feature = "test-support")]
    pub source_rotation: Quat,
    #[cfg(not(feature = "test-support"))]
    pub(crate) source_rotation: Quat,
    decoder: ChannelMixMatrix,
    matrix: ChannelMixMatrix,
    pub(crate) gain: f32,
    filter: acacia_audio_spatial::spatial::occlusion::OcclusionFilter,
    paths: paths::SoundfieldPaths,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

impl PreparedAmbisonic {
    pub fn new(
        options: AmbisonicOptions,
        output: &SpeakerLayout,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Box<Self>, AudioError> {
        let options = options.validate()?;
        let matrix_bytes = (2 * output.channels() * 4 + 16) * size_of::<f32>();
        let storage = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            (size_of::<Self>() + matrix_bytes) as u64,
        )?;
        Ok(Box::new(Self {
            options,
            source_rotation: Quat::IDENTITY,
            decoder: AmbisonicFormat::Ambix.decoding_matrix(output)?,
            matrix: ChannelMixMatrix::new(
                4,
                output.channels() as u16,
                vec![0.0; output.channels() * 4],
            )?,
            gain: 0.0,
            filter: Default::default(),
            paths: paths::SoundfieldPaths::new()?,
            _storage: storage,
        }))
    }

    pub(crate) fn output_channels(&self) -> usize {
        self.decoder.output_channels()
    }
    pub(crate) fn matrix(&self) -> &ChannelMixMatrix {
        if self.paths.enabled {
            &self.paths.identity
        } else {
            &self.matrix
        }
    }

    pub(crate) fn configure_occlusion(
        &mut self,
        params: &[Option<acacia_audio_spatial::OcclusionParams>;
             acacia_audio_spatial::MAX_LISTENERS],
        rate: u32,
    ) {
        self.paths.configure(params, rate);
    }

    pub(crate) fn requires_path_decode(&self) -> bool {
        self.paths.enabled
    }

    pub(crate) fn decode_paths(&mut self, input: &[f32], output: &mut Vec<f32>) {
        self.paths
            .decode(input, output, self.decoder.output_channels());
    }

    pub(crate) fn configure(
        &mut self,
        listeners: &ListenerSet,
        selection: ListenerSelection,
        spatial: Option<&PreparedSpatialParams>,
    ) {
        let selected = listeners.select(
            selection,
            spatial.map_or(Vec3::ZERO, |spatial| spatial.position),
        );
        self.paths.select(
            selected
                .iter()
                .fold(0, |mask, (index, _, _)| mask | (1 << index)),
        );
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
        let orientation = if self.options.space == AmbisonicSpace::World {
            self.source_rotation * self.options.rotation
        } else {
            self.options.rotation
        };
        let source = Mat3::from_quat(orientation) * basis;
        let mut gains = [0.0f64; 18 * 4];
        for (index, listener, weight) in selected.iter() {
            let listener_basis = if self.options.space == AmbisonicSpace::Listener {
                basis
            } else {
                let forward = listener.state.forward.as_dvec3().normalize();
                let left = listener.state.up.as_dvec3().cross(forward).normalize();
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
                    let value = decoder[0] * w
                        + decoder[1] * direction.y
                        + decoder[2] * direction.z
                        + decoder[3] * direction.x;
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

    pub(crate) fn filter(
        &mut self,
        samples: &mut [f32],
        channels: usize,
        rate: u32,
        spatial: Option<&PreparedSpatialParams>,
    ) {
        self.filter.configure(
            spatial.map_or(Default::default(), |spatial| spatial.occlusion),
            rate,
        );
        for frame in samples.chunks_exact_mut(channels) {
            for (channel, sample) in frame.iter_mut().enumerate() {
                *sample = self.filter.process(*sample, channel) * self.gain;
            }
        }
    }
    test_access! {

        pub(crate) fn reset(&mut self) {
            self.filter.reset();
            self.paths.reset();
        }
    }
}

#[cfg(test)]
#[path = "../tests/ambisonic_routing.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/ambisonic_memory.rs"]
mod memory_tests;

pub trait PreparedAmbisonicControlInternal {
    fn options(&self) -> AmbisonicOptions;
    fn set_source_rotation(&mut self, rotation: Quat);
}
impl PreparedAmbisonicControlInternal for PreparedAmbisonic {
    fn options(&self) -> AmbisonicOptions {
        self.options
    }
    fn set_source_rotation(&mut self, rotation: Quat) {
        self.source_rotation = rotation;
    }
}
