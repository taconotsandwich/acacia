use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, Weak};

use crate::{
    AudioError,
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
}

#[derive(Debug)]
pub(super) struct Response {
    pub direction: Vec3,
    pub samples: Box<[[f32; 2]]>,
}

impl HrtfDataset {
    pub fn new(sample_rate: u32, measurements: Vec<HrtfMeasurement>) -> Result<Self, AudioError> {
        let invalid = || AudioError::InvalidParameter {
            name: "HRTF dataset",
            reason: "requires 8–192 kHz, 1–4096 finite directions, and 1–2048 paired finite impulse samples",
        };
        if !(8_000..=192_000).contains(&sample_rate)
            || measurements.is_empty()
            || measurements.len() > 4096
        {
            return Err(invalid());
        }
        let frames = measurements.iter().map(|m| m.left.len()).max().unwrap();
        if frames == 0 || frames > 2048 {
            return Err(invalid());
        }
        let mut responses = Vec::with_capacity(measurements.len());
        for m in measurements {
            if !m.azimuth.is_finite()
                || !m.elevation.is_finite()
                || m.elevation.abs() > std::f32::consts::FRAC_PI_2
                || m.left.is_empty()
                || m.left.len() != m.right.len()
                || m.left
                    .iter()
                    .chain(&m.right)
                    .any(|sample| !sample.is_finite())
            {
                return Err(invalid());
            }
            let mut samples = vec![[0.0; 2]; frames];
            for (pair, (left, right)) in samples.iter_mut().zip(m.left.into_iter().zip(m.right)) {
                *pair = [left, right];
            }
            responses.push(Response {
                direction: direction(m.azimuth, m.elevation),
                samples: samples.into_boxed_slice(),
            });
        }
        Ok(Self {
            responses: responses.into_boxed_slice(),
            sample_rate,
            frames,
            kemar: false,
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    pub fn measurement_count(&self) -> usize {
        self.responses.len()
    }

    /// Prepare filters for an output rate before constructing any renderers.
    pub fn resampled(&self, sample_rate: u32) -> Result<Self, AudioError> {
        if !(8_000..=192_000).contains(&sample_rate) {
            return Err(AudioError::InvalidParameter {
                name: "HRTF sample rate",
                reason: "must be between 8 and 192 kHz",
            });
        }
        let frames = (self.frames as f64 * f64::from(sample_rate) / f64::from(self.sample_rate))
            .ceil() as usize;
        let mut scratch = ResampleScratch::default();
        let responses = self
            .responses
            .iter()
            .map(|response| {
                let mut input: Vec<_> = response.samples.iter().flatten().copied().collect();
                input.resize(input.len() + 2 * crate::resample::MAX_FILTER_LOOKAHEAD, 0.0);
                let mut output = Vec::with_capacity(frames * 2);
                convert_source_format_into(
                    &input,
                    ResampleSpec {
                        mix_matrix: None,
                        render_samples: true,
                        history: &[0.0; 2 * crate::resample::MAX_FILTER_LOOKAHEAD],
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
                // An impulse response preserves its integrated gain when its
                // sample spacing changes (unlike an ordinary audio waveform).
                let scale = self.sample_rate as f32 / sample_rate as f32;
                Response {
                    direction: response.direction,
                    samples: output
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|&[left, right]| [left * scale, right * scale])
                        .collect(),
                }
            })
            .collect();
        Ok(Self {
            responses,
            sample_rate,
            frames,
            kemar: false,
        })
    }

    pub fn kemar(sample_rate: u32) -> Result<Arc<Self>, AudioError> {
        static CACHE: OnceLock<Mutex<HashMap<u32, Weak<HrtfDataset>>>> = OnceLock::new();
        let mut cache = CACHE
            .get_or_init(Mutex::default)
            .lock()
            .expect("HRTF preparation cache");
        if let Some(dataset) = cache.get(&sample_rate).and_then(Weak::upgrade) {
            return Ok(dataset);
        }
        let source = kemar_measurements();
        let dataset = Self::new(44_100, source)?;
        let mut dataset = if sample_rate == 44_100 {
            dataset
        } else {
            dataset.resampled(sample_rate)?
        };
        dataset.kemar = true;
        let dataset = Arc::new(dataset);
        cache.retain(|_, dataset| dataset.strong_count() > 0);
        cache.insert(sample_rate, Arc::downgrade(&dataset));
        Ok(dataset)
    }
}

pub(super) fn direction(azimuth: f32, elevation: f32) -> Vec3 {
    Vec3::new(
        azimuth.sin() * elevation.cos(),
        elevation.sin(),
        azimuth.cos() * elevation.cos(),
    )
}

fn kemar_measurements() -> Vec<HrtfMeasurement> {
    // Format and attribution: data/KEMAR-LICENSE. Samples retain the compact
    // archive's original PCM values; mirror its symmetric normal-pinna data.
    let data = include_bytes!("../../../data/kemar.bin");
    let mut measurements = Vec::with_capacity(710);
    for record in data.as_chunks::<516>().0 {
        let elevation = f32::from(i16::from_le_bytes([record[0], record[1]])).to_radians();
        let degrees = u16::from_le_bytes([record[2], record[3]]);
        let azimuth = f32::from(degrees).to_radians();
        let samples = record[4..].as_chunks::<4>().0;
        let left: Vec<_> = samples
            .iter()
            .map(|&[low, high, _, _]| f32::from(i16::from_le_bytes([low, high])) / 32768.0)
            .collect();
        let right: Vec<_> = samples
            .iter()
            .map(|&[_, _, low, high]| f32::from(i16::from_le_bytes([low, high])) / 32768.0)
            .collect();
        if degrees != 0 && degrees != 180 {
            measurements.push(HrtfMeasurement {
                azimuth: -azimuth,
                elevation,
                left: right.clone(),
                right: left.clone(),
            });
        }
        measurements.push(HrtfMeasurement {
            azimuth,
            elevation,
            left,
            right,
        });
    }
    measurements
}
