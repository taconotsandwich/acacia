use acacia_audio_core::memory::AudioMemoryInternal;
use std::sync::Arc;

use acacia_audio_core::{
    AudioError, AudioMemory, AudioMemoryCategory,
    memory::{MemoryReservation, arc_storage_bytes},
    resample::{ResampleScratch, ResampleSpec, convert_source_format_into},
};
use glam::Vec3;

/// A measured stereo impulse response. Angles are radians: positive azimuth
/// points right, positive elevation points up, and zero points forward.
#[derive(Debug, Clone)]
pub struct HrtfMeasurement {
    pub azimuth: f32,
    pub elevation: f32,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

#[derive(Debug)]
pub struct HrtfDataset {
    pub(super) responses: Box<[Response]>,
    sample_rate: u32,
    pub(super) frames: usize,
    pub(super) kemar: bool,
    pub(super) storage: MemoryReservation,
}

#[derive(Debug)]
pub(super) struct Response {
    pub direction: Vec3,
    pub samples: Box<[[f32; 2]]>,
}

impl HrtfDataset {
    pub fn new(
        sample_rate: u32,
        measurements: &[HrtfMeasurement],
        memory: &AudioMemory,
    ) -> Result<Arc<Self>, AudioError> {
        validate_rate(sample_rate)?;
        if measurements.is_empty() || measurements.len() > 4096 {
            return Err(invalid());
        }
        let frames = measurements.iter().map(|m| m.left.len()).max().unwrap();
        if frames == 0 || frames > 2048 {
            return Err(invalid());
        }
        for measurement in measurements {
            if !measurement.azimuth.is_finite()
                || !measurement.elevation.is_finite()
                || measurement.elevation.abs() > std::f32::consts::FRAC_PI_2
                || measurement.left.is_empty()
                || measurement.left.len() != measurement.right.len()
                || measurement
                    .left
                    .iter()
                    .chain(&measurement.right)
                    .any(|s| !s.is_finite())
            {
                return Err(invalid());
            }
        }
        let storage = reserve_dataset(memory, measurements.len(), frames)?;
        let mut responses = Vec::with_capacity(measurements.len());
        for measurement in measurements {
            let mut samples = vec![[0.0; 2]; frames];
            for (pair, (&left, &right)) in samples
                .iter_mut()
                .zip(measurement.left.iter().zip(&measurement.right))
            {
                *pair = [left, right];
            }
            responses.push(Response {
                direction: direction(measurement.azimuth, measurement.elevation),
                samples: samples.into_boxed_slice(),
            });
        }
        Ok(Arc::new(Self {
            responses: responses.into_boxed_slice(),
            sample_rate,
            frames,
            kemar: false,
            storage,
        }))
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    pub fn measurement_count(&self) -> usize {
        self.responses.len()
    }

    /// Prepare filters for an output rate before constructing any renderers.
    pub fn resampled(
        &self,
        sample_rate: u32,
        memory: &AudioMemory,
    ) -> Result<Arc<Self>, AudioError> {
        validate_rate(sample_rate)?;
        let frames = (self.frames as f64 * f64::from(sample_rate) / f64::from(self.sample_rate))
            .ceil() as usize;
        let storage = reserve_dataset(memory, self.responses.len(), frames)?;
        let input_samples = (self.frames + acacia_audio_core::resample::MAX_FILTER_LOOKAHEAD) * 2;
        let output_samples = frames * 2;
        let _scratch_storage = memory.reserve(
            AudioMemoryCategory::Dsp,
            ((input_samples + output_samples) * size_of::<f32>() + ResampleScratch::storage_bytes())
                as u64,
        )?;
        let mut scratch = ResampleScratch::new(memory)?;
        let mut input = Vec::with_capacity(input_samples);
        let mut output = Vec::with_capacity(output_samples);
        let mut responses = Vec::with_capacity(self.responses.len());
        for response in &self.responses {
            input.clear();
            input.extend_from_slice(response.samples.as_flattened());
            input.resize(input_samples, 0.0);
            convert_source_format_into(
                &input,
                ResampleSpec {
                    mix_matrix: None,
                    render_samples: true,
                    history: &[0.0; 2 * acacia_audio_core::resample::MAX_FILTER_LOOKAHEAD],
                    input_channels: 2,
                    source_rate: f64::from(self.sample_rate).into(),
                    output_rate: sample_rate,
                    source_phase: 0.0,
                    output_channels: 2,
                    max_output_frames: frames,
                },
                &mut output,
                &mut scratch,
            );
            if output.len() != output_samples {
                return Err(invalid());
            }
            let scale = self.sample_rate as f32 / sample_rate as f32;
            responses.push(Response {
                direction: response.direction,
                samples: output
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&[left, right]| [left * scale, right * scale])
                    .collect(),
            });
        }
        Ok(Arc::new(Self {
            responses: responses.into_boxed_slice(),
            sample_rate,
            frames,
            kemar: false,
            storage,
        }))
    }

    pub fn kemar(sample_rate: u32, memory: &AudioMemory) -> Result<Arc<Self>, AudioError> {
        validate_rate(sample_rate)?;
        memory.kemar_dataset(sample_rate, || {
            let source = Self::kemar_source(memory)?;
            let mut dataset = if sample_rate == 44_100 {
                source
            } else {
                source.resampled(sample_rate, memory)?
            };
            Arc::get_mut(&mut dataset)
                .expect("new dataset has one owner")
                .kemar = true;
            Ok(dataset)
        })
    }

    fn kemar_source(memory: &AudioMemory) -> Result<Arc<Self>, AudioError> {
        let data = include_bytes!("../../../data/kemar.bin");
        let count = data
            .as_chunks::<516>()
            .0
            .iter()
            .map(|record| {
                let degrees = u16::from_le_bytes([record[2], record[3]]);
                if degrees == 0 || degrees == 180 { 1 } else { 2 }
            })
            .sum();
        let storage = reserve_dataset(memory, count, 128)?;
        let mut responses = Vec::with_capacity(count);
        // data/KEMAR-LICENSE describes the compact symmetric normal-pinna archive.
        for record in data.as_chunks::<516>().0 {
            let elevation = f32::from(i16::from_le_bytes([record[0], record[1]])).to_radians();
            let degrees = u16::from_le_bytes([record[2], record[3]]);
            let azimuth = f32::from(degrees).to_radians();
            for mirrored in [true, false] {
                if mirrored && (degrees == 0 || degrees == 180) {
                    continue;
                }
                let samples = record[4..]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|pair| {
                        let left = f32::from(i16::from_le_bytes([pair[0], pair[1]])) / 32768.0;
                        let right = f32::from(i16::from_le_bytes([pair[2], pair[3]])) / 32768.0;
                        if mirrored {
                            [right, left]
                        } else {
                            [left, right]
                        }
                    })
                    .collect();
                responses.push(Response {
                    direction: direction(if mirrored { -azimuth } else { azimuth }, elevation),
                    samples,
                });
            }
        }
        Ok(Arc::new(Self {
            responses: responses.into_boxed_slice(),
            sample_rate: 44_100,
            frames: 128,
            kemar: true,
            storage,
        }))
    }
}

fn reserve_dataset(
    memory: &AudioMemory,
    count: usize,
    frames: usize,
) -> Result<MemoryReservation, AudioError> {
    let bytes = frames
        .checked_mul(size_of::<[f32; 2]>())
        .and_then(|bytes| bytes.checked_add(size_of::<Response>()))
        .and_then(|bytes| bytes.checked_mul(count))
        .and_then(|bytes| bytes.checked_add(arc_storage_bytes::<HrtfDataset>()))
        .filter(|bytes| *bytes <= isize::MAX as usize)
        .ok_or_else(invalid)?;
    memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)
}

fn validate_rate(sample_rate: u32) -> Result<(), AudioError> {
    if (8000..=192000).contains(&sample_rate) {
        Ok(())
    } else {
        Err(invalid())
    }
}

fn invalid() -> AudioError {
    AudioError::InvalidParameter {
        name: "HRTF dataset",
        reason: "requires 8–192 kHz, 1–4096 finite directions, and paired finite impulse samples in addressable storage",
    }
}

pub(super) fn direction(azimuth: f32, elevation: f32) -> Vec3 {
    Vec3::new(
        azimuth.sin() * elevation.cos(),
        elevation.sin(),
        azimuth.cos() * elevation.cos(),
    )
}
