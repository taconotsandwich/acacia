use super::HrtfSpatializer;
use crate::dsp::{DspEffect, Peaking};

const HEAD_RADIUS_METERS: f32 = 0.0875;
const SOUND_SPEED: f32 = 343.0;

pub struct StructuralHrtf {
    sample_rate: u32,
    delay: Box<[f32]>,
    write: usize,
    ear_delay: [f32; 2],
    shadow: [f32; 2],
    low: [f32; 2],
    pole: f32,
    notch: Peaking,
    direction: [f32; 2],
}

impl StructuralHrtf {
    pub fn new(sample_rate: u32) -> Self {
        let sample_rate = sample_rate.max(1);
        let maximum_itd = HEAD_RADIUS_METERS / SOUND_SPEED * (std::f32::consts::FRAC_PI_2 + 1.0);
        let mut result = Self {
            sample_rate,
            delay: vec![0.0; (maximum_itd * sample_rate as f32).ceil() as usize + 2]
                .into_boxed_slice(),
            write: 0,
            ear_delay: [0.0; 2],
            shadow: [1.0; 2],
            low: [0.0; 2],
            pole: (-1.0 / (sample_rate as f32 * HEAD_RADIUS_METERS / SOUND_SPEED)).exp(),
            notch: Peaking::new(sample_rate),
            direction: [f32::NAN; 2],
        };
        result.set_direction(0.0, 0.0);
        result
    }

    fn delayed(&self, delay: f32) -> f32 {
        let integer = delay.floor() as usize;
        let fraction = delay - integer as f32;
        let first = (self.write + self.delay.len() - integer) % self.delay.len();
        let second = (first + self.delay.len() - 1) % self.delay.len();
        self.delay[first] * (1.0 - fraction) + self.delay[second] * fraction
    }
}

impl HrtfSpatializer for StructuralHrtf {
    fn set_direction(&mut self, azimuth: f32, elevation: f32) {
        let azimuth = if azimuth.is_finite() { azimuth } else { 0.0 };
        let elevation = if elevation.is_finite() {
            elevation
        } else {
            0.0
        };
        if self.direction == [azimuth, elevation] {
            return;
        }
        self.direction = [azimuth, elevation];
        let lateral = (azimuth.sin() * elevation.cos()).clamp(-1.0, 1.0);
        let angle = lateral.asin().abs();
        let itd =
            HEAD_RADIUS_METERS / SOUND_SPEED * (angle + angle.sin()) * self.sample_rate as f32;
        self.ear_delay = if lateral >= 0.0 {
            [itd, 0.0]
        } else {
            [0.0, itd]
        };
        self.shadow = [1.0 - 0.9 * lateral, 1.0 + 0.9 * lateral];
        let rear = (1.0 - azimuth.cos()) * 0.5;
        let frequency = (8000.0 + 3000.0 * elevation.sin())
            .clamp(20.0, (self.sample_rate as f32 * 0.45).max(20.0));
        self.notch.set_param(0, frequency);
        self.notch.set_param(1, 3.0);
        self.notch.set_param(2, -6.0 - 6.0 * rear);
    }

    fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        let mono = 0.5 * (input[0] + input[1]);
        self.delay[self.write] = if mono.is_finite() { mono } else { 0.0 };
        let mut output = [0.0; 2];
        for (ear, value) in output.iter_mut().enumerate() {
            let delayed = self.delayed(self.ear_delay[ear]);
            self.low[ear] = delayed + self.pole * (self.low[ear] - delayed);
            *value = (self.low[ear] + self.shadow[ear] * (delayed - self.low[ear]))
                * std::f32::consts::FRAC_1_SQRT_2;
        }
        self.write = (self.write + 1) % self.delay.len();
        self.notch.process(&mut output, 1, 2, self.sample_rate);
        output
    }

    fn reset(&mut self) {
        self.delay.fill(0.0);
        self.low.fill(0.0);
        self.write = 0;
        self.notch.reset();
    }
    fn tail_frames(&self) -> usize {
        self.delay.len() + 32
    }
}
