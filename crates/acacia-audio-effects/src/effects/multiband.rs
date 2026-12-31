//! Three- or four-band dynamics with fourth-order Linkwitz–Riley crossovers.
//! The low band receives the upper crossover's all-pass response so the
//! bands sum flat at unity gain. Optional lookahead delays the program
//! bands while the linked detectors analyze the current input. The fourth
//! band stays out of the signal path until `TOP_MIX` rises above zero.

use super::{
    AudioEffectKind, AudioEffectParameterInfo, AudioEffectProcessor, AudioProcessorSnapshotError, MAX_CHANNELS,
    clamp_param, db_to_gain, defaults, flush_non_finite, gain_to_db, input_samples, smoothing_coefficient, snapshot,
};

mod config;
mod crossover;
use crossover::Crossover;
mod lookahead;
mod state;
mod top;
pub use config::DynamicsBandConfig;
use top::TopBand;

/// Parameters from here on belong to the fourth band.
const FIRST_TOP_PARAM: usize = 24;

/// Ratios above one compress, and ratios below one expand. Above the upper
/// threshold compression reduces gain; below the lower threshold it raises
/// gain. Dynamics gain is bounded to -96..=36 dB before band makeup gain.
/// Attack/release times settle the linked peak envelope to within 0.1%.
/// Requested crossover frequencies are sorted and limited below Nyquist;
/// each effective lower threshold is limited to its upper threshold.
/// Live band and crossover changes settle over five milliseconds. Parameter
/// queries return the requested target; lookahead changes take effect at once.
pub struct MultibandDynamics {
    values: [f32; 24],
    effective: [f32; 24],
    ramp_remaining: usize,
    started: bool,
    lookahead: lookahead::Lookahead,
    sample_rate: u32,
    channels: usize,
    lower: Crossover,
    upper: Crossover,
    low_phase: Crossover,
    detector_lower: Crossover,
    detector_upper: Crossover,
    detector_low_phase: Crossover,
    top: TopBand,
    sidechain: Option<acacia_audio_core::AudioBusId>,
    envelopes: [f32; 3],
    attack: [f32; 3],
    release: [f32; 3],
}

impl MultibandDynamics {
    pub const LOW_CROSSOVER_HZ: usize = 0;
    pub const HIGH_CROSSOVER_HZ: usize = 1;
    pub const LOW_UPPER_THRESHOLD_DB: usize = 2;
    pub const LOW_UPPER_RATIO: usize = 3;
    pub const LOW_LOWER_THRESHOLD_DB: usize = 4;
    pub const LOW_LOWER_RATIO: usize = 5;
    pub const LOW_ATTACK_MS: usize = 6;
    pub const LOW_RELEASE_MS: usize = 7;
    pub const LOW_GAIN_DB: usize = 8;
    pub const MID_UPPER_THRESHOLD_DB: usize = 9;
    pub const MID_UPPER_RATIO: usize = 10;
    pub const MID_LOWER_THRESHOLD_DB: usize = 11;
    pub const MID_LOWER_RATIO: usize = 12;
    pub const MID_ATTACK_MS: usize = 13;
    pub const MID_RELEASE_MS: usize = 14;
    pub const MID_GAIN_DB: usize = 15;
    pub const HIGH_UPPER_THRESHOLD_DB: usize = 16;
    pub const HIGH_UPPER_RATIO: usize = 17;
    pub const HIGH_LOWER_THRESHOLD_DB: usize = 18;
    pub const HIGH_LOWER_RATIO: usize = 19;
    pub const HIGH_ATTACK_MS: usize = 20;
    pub const HIGH_RELEASE_MS: usize = 21;
    pub const HIGH_GAIN_DB: usize = 22;
    pub const LOOKAHEAD_MS: usize = 23;
    pub const TOP_CROSSOVER_HZ: usize = 24;
    pub const TOP_UPPER_THRESHOLD_DB: usize = 25;
    pub const TOP_UPPER_RATIO: usize = 26;
    pub const TOP_LOWER_THRESHOLD_DB: usize = 27;
    pub const TOP_LOWER_RATIO: usize = 28;
    pub const TOP_ATTACK_MS: usize = 29;
    pub const TOP_RELEASE_MS: usize = 30;
    pub const TOP_GAIN_DB: usize = 31;
    pub const TOP_MIX: usize = 32;
    pub const PARAMS: &'static [AudioEffectParameterInfo] = &[
        AudioEffectParameterInfo::new("low_crossover_hz", 10.0, 20_000.0, 200.0),
        AudioEffectParameterInfo::new("high_crossover_hz", 10.0, 20_000.0, 3000.0),
        AudioEffectParameterInfo::new("low_upper_threshold_db", -96.0, 24.0, -18.0),
        AudioEffectParameterInfo::new("low_upper_ratio", 0.125, 20.0, 1.0),
        AudioEffectParameterInfo::new("low_lower_threshold_db", -96.0, 24.0, -60.0),
        AudioEffectParameterInfo::new("low_lower_ratio", 0.125, 20.0, 1.0),
        AudioEffectParameterInfo::new("low_attack_ms", 0.0, 2000.0, 10.0),
        AudioEffectParameterInfo::new("low_release_ms", 0.0, 10_000.0, 100.0),
        AudioEffectParameterInfo::new("low_gain_db", -24.0, 24.0, 0.0),
        AudioEffectParameterInfo::new("mid_upper_threshold_db", -96.0, 24.0, -18.0),
        AudioEffectParameterInfo::new("mid_upper_ratio", 0.125, 20.0, 1.0),
        AudioEffectParameterInfo::new("mid_lower_threshold_db", -96.0, 24.0, -60.0),
        AudioEffectParameterInfo::new("mid_lower_ratio", 0.125, 20.0, 1.0),
        AudioEffectParameterInfo::new("mid_attack_ms", 0.0, 2000.0, 10.0),
        AudioEffectParameterInfo::new("mid_release_ms", 0.0, 10_000.0, 100.0),
        AudioEffectParameterInfo::new("mid_gain_db", -24.0, 24.0, 0.0),
        AudioEffectParameterInfo::new("high_upper_threshold_db", -96.0, 24.0, -18.0),
        AudioEffectParameterInfo::new("high_upper_ratio", 0.125, 20.0, 1.0),
        AudioEffectParameterInfo::new("high_lower_threshold_db", -96.0, 24.0, -60.0),
        AudioEffectParameterInfo::new("high_lower_ratio", 0.125, 20.0, 1.0),
        AudioEffectParameterInfo::new("high_attack_ms", 0.0, 2000.0, 10.0),
        AudioEffectParameterInfo::new("high_release_ms", 0.0, 10_000.0, 100.0),
        AudioEffectParameterInfo::new("high_gain_db", -24.0, 24.0, 0.0),
        AudioEffectParameterInfo::new("lookahead_ms", 0.0, lookahead::MAX_MS, 0.0),
        AudioEffectParameterInfo::new("top_crossover_hz", 10.0, 20_000.0, 8000.0),
        AudioEffectParameterInfo::new("top_upper_threshold_db", -96.0, 24.0, -18.0),
        AudioEffectParameterInfo::new("top_upper_ratio", 0.125, 20.0, 1.0),
        AudioEffectParameterInfo::new("top_lower_threshold_db", -96.0, 24.0, -60.0),
        AudioEffectParameterInfo::new("top_lower_ratio", 0.125, 20.0, 1.0),
        AudioEffectParameterInfo::new("top_attack_ms", 0.0, 2000.0, 10.0),
        AudioEffectParameterInfo::new("top_release_ms", 0.0, 10_000.0, 100.0),
        AudioEffectParameterInfo::new("top_gain_db", -24.0, 24.0, 0.0),
        AudioEffectParameterInfo::new("top_mix", 0.0, 1.0, 0.0),
    ];

    pub fn new(
        max_frames: usize,
        channels: usize,
        sample_rate: u32,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        let mut effect = Self {
            values: defaults(Self::PARAMS),
            effective: defaults(Self::PARAMS),
            ramp_remaining: 0,
            started: false,
            lookahead: lookahead::Lookahead::new(max_frames, channels, sample_rate, memory)?,
            sample_rate,
            channels: 0,
            lower: Crossover::new(sample_rate),
            upper: Crossover::new(sample_rate),
            low_phase: Crossover::new(sample_rate),
            detector_lower: Crossover::new(sample_rate),
            detector_upper: Crossover::new(sample_rate),
            detector_low_phase: Crossover::new(sample_rate),
            top: TopBand::new(sample_rate),
            sidechain: None,
            envelopes: [0.0; 3],
            attack: [0.0; 3],
            release: [0.0; 3],
        };
        effect.recompute();
        Ok(effect)
    }

    fn recompute(&mut self) {
        self.lookahead
            .set_delay(self.values[Self::LOOKAHEAD_MS], self.sample_rate);
        let low = self.effective[0].min(self.effective[1]);
        let high = self.effective[0].max(self.effective[1]);
        self.lower.set_cutoff(low);
        self.upper.set_cutoff(high);
        self.low_phase.set_cutoff(high);
        self.detector_lower.set_cutoff(low);
        self.detector_upper.set_cutoff(high);
        self.detector_low_phase.set_cutoff(high);
        self.top.recompute(high, self.sample_rate);
        for band in 0..3 {
            let base = 2 + band * 7;
            self.attack[band] = smoothing_coefficient(self.effective[base + 4], self.sample_rate);
            self.release[band] = smoothing_coefficient(self.effective[base + 5], self.sample_rate);
        }
    }

    fn advance_parameters(&mut self) {
        if self.ramp_remaining == 0 {
            return;
        }
        for (effective, target) in self.effective[..Self::LOOKAHEAD_MS]
            .iter_mut()
            .zip(&self.values[..Self::LOOKAHEAD_MS])
        {
            *effective += (*target - *effective) / self.ramp_remaining as f32;
        }
        self.top.ramp(self.ramp_remaining);
        self.ramp_remaining -= 1;
        if self.ramp_remaining == 0 {
            self.effective = self.values;
            self.top.settle();
        }
        self.recompute();
    }

    fn band_gain(&mut self, band: usize, samples: &[f32]) -> f32 {
        let peak = samples.iter().fold(0.0f32, |peak, x| peak.max(x.abs()));
        let base = 2 + band * 7;
        dynamics_gain(
            &mut self.envelopes[band],
            self.attack[band],
            self.release[band],
            peak,
            &self.effective[base..base + 7],
        )
    }
}

impl AudioEffectProcessor for MultibandDynamics {
    fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::size(self.kind(), self.snapshot_state())
    }
    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::write(self.kind(), self.snapshot_state(), output)
    }
    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        self.restore_state(input)
    }

    fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        sample_rate: u32,
        sidechain: Option<super::AudioEffectSidechain<'_>>,
    ) {
        let Some(samples) = input_samples(buffer, frames, channels) else {
            return;
        };
        if self.sample_rate != sample_rate || self.channels != channels {
            self.sample_rate = sample_rate;
            self.channels = channels;
            self.reset();
            self.recompute();
        }
        let count = channels.min(self.lookahead.channels());
        let detector_delay = if self.sidechain.is_some() {
            self.lookahead
                .key_delay()
                .saturating_sub(sidechain.map_or(self.lookahead.key_delay(), super::AudioEffectSidechain::delay_frames))
        } else {
            0
        };
        self.started = true;
        for (index, frame) in samples.chunks_exact_mut(channels).enumerate() {
            self.advance_parameters();
            let mut bands = split_bands(
                &mut self.lower,
                &mut self.upper,
                &mut self.low_phase,
                &frame[..count],
                sample_rate,
            );
            let top = self
                .top
                .running()
                .then(|| self.top.split_program(&mut bands, count, sample_rate));
            let mut top_peak = top.map_or(0.0, |line| peak(&line[..count]));
            let detector = if self.sidechain.is_some() {
                let silence = [0.0; MAX_CHANNELS];
                let input = sidechain
                    .and_then(|input| input.frame(index))
                    .unwrap_or(&silence[..count]);
                let input = &input[..input.len().min(MAX_CHANNELS)];
                let mut bands = split_bands(
                    &mut self.detector_lower,
                    &mut self.detector_upper,
                    &mut self.detector_low_phase,
                    input,
                    sample_rate,
                );
                if top.is_some() {
                    let line = self.top.split_detector(&mut bands, input.len(), sample_rate);
                    top_peak = peak(&line[..input.len()]);
                }
                bands.map(|band| peak(&band[..input.len()]))
            } else {
                bands.map(|band| peak(&band[..count]))
            };
            let peaks = self.lookahead.record(
                [&bands[0][..count], &bands[1][..count], &bands[2][..count]],
                detector,
                detector_delay,
            );
            let gains = [
                self.band_gain(0, &[peaks[0]]),
                self.band_gain(1, &[peaks[1]]),
                self.band_gain(2, &[peaks[2]]),
            ];
            self.lookahead.mix(gains, &mut frame[..count]);
            if let Some(line) = top {
                let top_peak = self.lookahead.record_top(&line[..count], top_peak, detector_delay);
                let gain = self.top.gain(top_peak);
                self.lookahead.add_top(gain, &mut frame[..count]);
                if self.top.finish_frame(self.lookahead.capacity()) {
                    self.lookahead.reset_top();
                }
            }
            self.lookahead.advance();
        }
        flush_non_finite(samples);
    }

    fn reset(&mut self) {
        self.lower.reset();
        self.upper.reset();
        self.low_phase.reset();
        self.detector_lower.reset();
        self.detector_upper.reset();
        self.detector_low_phase.reset();
        self.top.reset();
        self.envelopes = [0.0; 3];
        self.lookahead.reset();
        self.effective = self.values;
        self.ramp_remaining = 0;
        self.started = false;
        self.recompute();
    }

    fn sidechain(&self) -> Option<acacia_audio_core::AudioBusId> {
        self.sidechain
    }

    fn set_sidechain(&mut self, key: Option<acacia_audio_core::AudioBusId>) -> bool {
        if self.sidechain != key {
            self.sidechain = key;
            self.lookahead.set_key_delay(key.is_some());
            self.detector_lower.reset();
            self.detector_upper.reset();
            self.detector_low_phase.reset();
            self.top.reset_detector();
            self.envelopes = [0.0; 3];
        }
        true
    }

    fn latency_frames(&self) -> usize {
        self.lookahead.frames()
    }

    fn tail_samples(&self) -> usize {
        self.tail_samples_with_params(&[])
    }

    fn tail_samples_with_params(&self, ranges: &[super::AudioEffectParameterRange]) -> usize {
        // Bound the IIR decay conservatively to twenty periods of the lower
        // crossover. Dynamics may amplify that decay but generate no signal.
        let cutoff = self.values[0]
            .min(self.values[1])
            .min(self.effective[0])
            .min(self.effective[1])
            .min(0.49 * self.sample_rate.max(1) as f32);
        let delay = super::tail::bounds(
            Self::PARAMS,
            ranges,
            Self::LOOKAHEAD_MS,
            self.values[Self::LOOKAHEAD_MS],
        )
        .1;
        ((20.0 * self.sample_rate.max(1) as f32 / cutoff).ceil() as usize)
            .saturating_add(self.lookahead.delay_frames(delay, self.sample_rate))
            .saturating_add(self.lookahead.key_delay())
    }

    fn set_param(&mut self, index: usize, value: crate::effects::AudioEffectParameterValue<'_>) -> bool {
        let Some(value) = clamp_param(Self::PARAMS, index, value) else {
            return false;
        };
        let immediate = !self.started || index == Self::LOOKAHEAD_MS;
        if let Some(index) = index.checked_sub(FIRST_TOP_PARAM) {
            if self.top.value(index) == Some(value) {
                return true;
            }
            self.top.set_value(index, value, immediate);
        } else {
            if self.values[index] == value {
                return true;
            }
            self.values[index] = value;
            if immediate {
                self.effective[index] = value;
            }
        }
        if immediate {
            self.recompute();
        } else {
            self.ramp_remaining = super::frames_for_ms(5.0, self.sample_rate).max(1);
        }
        true
    }

    fn param(&self, index: usize) -> Option<crate::effects::AudioEffectParameterValue<'_>> {
        let top = || self.top.value(index.checked_sub(FIRST_TOP_PARAM)?);
        self.values.get(index).copied().or_else(top).map(Into::into)
    }

    fn params(&self) -> &'static [AudioEffectParameterInfo] {
        Self::PARAMS
    }

    fn name(&self) -> &'static str {
        crate::engine::effect_name(self.kind())
    }

    fn kind(&self) -> AudioEffectKind {
        AudioEffectKind::MultibandDynamics
    }
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()))
}

/// One band's linked gain for a detector peak. `band` holds its seven
/// parameters in table order, from upper threshold through makeup gain.
fn dynamics_gain(envelope: &mut f32, attack: f32, release: f32, peak: f32, band: &[f32]) -> f32 {
    let coefficient = if peak > *envelope { attack } else { release };
    *envelope = coefficient * *envelope + (1.0 - coefficient) * peak;
    let level = gain_to_db(*envelope);
    let upper = band[0];
    let lower = band[2].min(upper);
    let adjustment = if level > upper {
        (level - upper) * (band[1].recip() - 1.0)
    } else if level < lower {
        (level - lower) * (band[3].recip() - 1.0)
    } else {
        0.0
    };
    db_to_gain(adjustment.clamp(-96.0, 36.0) + band[6])
}

fn split_bands(
    lower: &mut Crossover,
    upper: &mut Crossover,
    low_phase: &mut Crossover,
    input: &[f32],
    rate: u32,
) -> [[f32; MAX_CHANNELS]; 3] {
    let count = input.len();
    let (low, rest) = lower.split(input, rate);
    let (mid, high) = upper.split(&rest[..count], rate);
    let (low_low, low_high) = low_phase.split(&low[..count], rate);
    let low = std::array::from_fn(|channel| low_low[channel] + low_high[channel]);
    [low, mid, high]
}

#[cfg(test)]
#[path = "../tests/effects/multiband.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/effects/multiband_lookahead.rs"]
mod lookahead_tests;

#[cfg(test)]
#[path = "../tests/effects/multiband_transitions.rs"]
mod transition_tests;

#[cfg(test)]
#[path = "../tests/effects/multiband_sidechain.rs"]
mod sidechain_tests;
