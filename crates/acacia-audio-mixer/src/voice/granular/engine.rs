use super::*;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{MemoryReservation, buffer::DspBuffer};
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};

#[cfg(feature = "test-support")]
pub mod snapshot;
#[cfg(not(feature = "test-support"))]
mod snapshot;
test_access! {

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct Grain {
    position: f64,
    step: f64,
    age: u32,
    frames: u32,
    gains: [f32; 2],
    envelope: GrainEnvelope,
    looping: bool,
}
}

/// Prepared on the control thread, including the bounded grain pool. Rendering
/// sums grains without normalization; control density and volume for headroom.
#[derive(Debug)]
pub struct Granulator {
    data: Arc<[f32]>,
    channels: usize,
    rate: u32,
    options: GranularOptions,
    grains: DspBuffer<Option<Grain>>,
    position: f64,
    seek_target: f64,
    seek_left: u64,
    spawn_phase: f64,
    noise: u32,
    dropped: u64,
    keyed_off: bool,
    monitor: GranularMonitor,
    _storage: MemoryReservation,
}

impl Granulator {
    pub(crate) fn capture_samples(&self) -> (&[f32], u32, u16) {
        (&self.data, self.rate, self.channels as u16)
    }
    pub(crate) fn capture_data(&self) -> &Arc<[f32]> {
        &self.data
    }
    fn frames(&self) -> f64 {
        (self.data.len() / self.channels) as f64
    }
    test_access! {

        pub(crate) fn set_options(&mut self, options: GranularOptions) {
            if options.max_grains != self.options.max_grains {
                return;
            }
            if options.seed != self.options.seed {
                self.noise = options.seed.max(1);
            }
            self.options = options;
        }
    }

    test_access! {

        /// A seek moves future grain origins; existing grains finish their windows.
        /// While interpolating, the seek owns the playhead; playback resumes after it.
        pub(crate) fn seek(&mut self, seconds: f64, fade_seconds: f32, output_rate: u32) {
            self.seek_target = seconds * f64::from(self.rate);
            self.seek_left = (f64::from(fade_seconds) * f64::from(output_rate)).round() as u64;
            if self.seek_left == 0 {
                self.position = self.seek_target;
            }
            self.publish();
        }
    }

    test_access! {

        pub(crate) fn key_off(&mut self) {
            self.keyed_off = true;
        }
    }

    pub(crate) fn restart(&mut self) {
        self.grains.fill(None);
        self.position = 0.0;
        self.seek_target = 0.0;
        self.seek_left = 0;
        self.spawn_phase = 1.0;
        self.noise = self.options.seed.max(1);
        self.dropped = 0;
        self.keyed_off = false;
    }
    test_access! {

        pub(crate) fn finished(&self) -> bool {
            (self.keyed_off
                || (!self.options.looping
                    && self.seek_left == 0
                    && !(0.0..self.frames()).contains(&self.position)))
                && self.grains.iter().all(Option::is_none)
        }
    }

    test_access! {

        pub(crate) fn publish(&self) {
            self.monitor.publish(GranularStatus {
                playhead_seconds: self.position / f64::from(self.rate),
                active_grains: self.grains.iter().filter(|g| g.is_some()).count() as u32,
                dropped_grains: self.dropped,
            });
        }
    }

    test_access! {

        pub(crate) fn sample(&mut self, output_rate: u32, voice_playback_rate: f32) -> [f32; 2] {
            let frames = self.frames();
            if self.options.looping && self.seek_left == 0 {
                self.position = self.position.rem_euclid(frames);
            }
            if !self.keyed_off
                && (0.0..frames).contains(&self.position)
                && self.options.grains_per_second > 0.0
            {
                while self.spawn_phase >= 1.0 {
                    self.spawn_phase -= 1.0;
                    self.spawn(output_rate);
                }
                self.spawn_phase += f64::from(self.options.grains_per_second) / f64::from(output_rate);
            }
            let mut output = [0.0; 2];
            for slot in &mut self.grains {
                let Some(grain) = slot else {
                    continue;
                };
                let phase = f64::from(grain.age) / f64::from(grain.frames - 1);
                let window = match grain.envelope {
                    GrainEnvelope::Hann => (0.5 - 0.5 * (std::f64::consts::TAU * phase).cos()) as f32,
                    GrainEnvelope::Triangle => (1.0 - (2.0 * phase - 1.0).abs()) as f32,
                    GrainEnvelope::Sine => (std::f64::consts::PI * phase).sin() as f32,
                    GrainEnvelope::Trapezoid => (phase.min(1.0 - phase) * 4.0).min(1.0) as f32,
                };
                for (channel, value) in output.iter_mut().enumerate() {
                    *value += sample(
                        &self.data,
                        self.channels,
                        channel.min(self.channels - 1),
                        grain.position,
                        grain.looping,
                    ) * grain.gains[channel]
                        * window;
                }
                grain.position += grain.step * f64::from(voice_playback_rate);
                if grain.looping {
                    grain.position = grain.position.rem_euclid(frames);
                }
                grain.age += 1;
                if grain.age == grain.frames {
                    *slot = None;
                }
            }
            if self.seek_left > 0 {
                self.position += (self.seek_target - self.position) / self.seek_left as f64;
                self.seek_left -= 1;
            } else {
                self.position += f64::from(self.options.playback_rate) * f64::from(self.rate)
                    / f64::from(output_rate);
                if self.options.looping {
                    self.position = self.position.rem_euclid(frames);
                } else {
                    self.position = self.position.clamp(-1.0, frames);
                }
            }
            output
        }
    }

    fn random(&mut self) -> f64 {
        self.noise ^= self.noise << 13;
        self.noise ^= self.noise >> 17;
        self.noise ^= self.noise << 5;
        f64::from(self.noise) / (f64::from(u32::MAX) + 1.0)
    }
    fn bipolar(&mut self) -> f64 {
        self.random() * 2.0 - 1.0
    }

    fn spawn(&mut self, rate: u32) {
        if self.random() >= f64::from(self.options.probability) {
            return;
        }
        let options = self.options;
        // Consume the same random sequence even when the pool is saturated.
        let duration = (f64::from(options.grain_seconds)
            * (1.0 + self.bipolar() * f64::from(options.duration_spread)))
        .clamp(0.001, 10.0);
        let position = self.position
            + self.bipolar() * f64::from(options.position_spread_seconds) * f64::from(self.rate);
        let pitch = f64::from(options.grain_pitch)
            * 2.0_f64.powf(self.bipolar() * f64::from(options.pitch_spread_semitones) / 12.0);
        let pan = (f64::from(options.pan) + self.bipolar() * f64::from(options.pan_spread))
            .clamp(-1.0, 1.0);
        let volume = (f64::from(options.volume) + self.bipolar() * f64::from(options.volume_spread))
            .clamp(0.0, 4.0) as f32;
        let Some(slot) = self.grains.iter_mut().find(|g| g.is_none()) else {
            self.dropped = self.dropped.saturating_add(1);
            return;
        };
        let angle = (pan + 1.0) * std::f64::consts::FRAC_PI_4;
        *slot = Some(Grain {
            position,
            step: pitch * f64::from(self.rate) / f64::from(rate),
            age: 0,
            frames: (duration * f64::from(rate)).round().max(2.0) as u32,
            gains: [angle.cos() as f32 * volume, angle.sin() as f32 * volume],
            envelope: options.envelope,
            looping: options.looping,
        });
    }
}
test_access! {

// Fractional source positions use linear interpolation. Samples beyond a
// non-looping source are silent, while looped grains wrap across the seam.
fn sample(data: &[f32], channels: usize, channel: usize, position: f64, looping: bool) -> f32 {
    let frames = data.len() / channels;
    let position = if looping {
        position.rem_euclid(frames as f64)
    } else {
        position
    };
    let index = position.floor() as i64;
    let at = |index: i64| {
        let index = if looping {
            index.rem_euclid(frames as i64)
        } else {
            index
        };
        if index < 0 || index >= frames as i64 {
            0.0
        } else {
            data[index as usize * channels + channel]
        }
    };
    let left = at(index);
    left + (at(index + 1) - left) * (position - position.floor()) as f32
}
}

#[cfg(test)]
#[path = "../../tests/voice/granular_memory.rs"]
mod memory_tests;

pub trait GranulatorInternal: Sized {
    fn duration(&self) -> f64;

    fn monitor(&self) -> GranularMonitor;

    fn new(
        clip: &AudioClip,
        options: GranularOptions,
        memory: &AudioMemory,
    ) -> Result<Box<Self>, AudioError>;

    fn options(&self) -> GranularOptions;
}

impl GranulatorInternal for Granulator {
    fn duration(&self) -> f64 {
        self.frames() / f64::from(self.rate)
    }

    fn monitor(&self) -> GranularMonitor {
        self.monitor.clone()
    }

    fn new(
        clip: &AudioClip,
        options: GranularOptions,
        memory: &AudioMemory,
    ) -> Result<Box<Self>, AudioError> {
        options.validate()?;
        let data = validate_clip(clip)?;
        let storage = memory.reserve(AudioMemoryCategory::Dsp, size_of::<Self>() as u64)?;
        let grains = DspBuffer::filled(usize::from(options.max_grains), None, memory)?;
        let monitor = GranularMonitor::new(memory)?;
        memory.admit(std::iter::once(clip))?;
        Ok(Box::new(Self {
            data: Arc::clone(data),
            channels: usize::from(clip.channels),
            rate: clip.sample_rate,
            options,
            grains,
            position: 0.0,
            seek_target: 0.0,
            seek_left: 0,
            spawn_phase: 1.0,
            noise: options.seed.max(1),
            dropped: 0,
            keyed_off: false,
            monitor,
            _storage: storage,
        }))
    }

    fn options(&self) -> GranularOptions {
        self.options
    }
}
