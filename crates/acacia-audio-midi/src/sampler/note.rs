use super::{
    channel::Channel,
    envelope::{Envelope, EnvelopeKind},
};
use crate::{MidiArticulation, MidiRegion, MidiSampleBank};
use acacia_audio_core::AudioClipData;
use acacia_audio_core::resample::{BufferedLoop, ResampleScratch, buffered_frame};
test_access! {

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(super) struct Note {
    pub channel: u8,
    pub key: u8,
    pub effective_key: u8,
    pub instrument: usize,
    pub region: usize,
    pub serial: u64,
    pub held: bool,
    pub sostenuto: bool,
    pub released: bool,
    #[serde(rename = "position_bits", with = "super::recording::bits")]
    pub position: f64,
    pub wrapped: bool,
    velocity_gain: f32,
    age: u64,
    amplitude: Envelope,
    pitch: Envelope,
    finished: bool,
}
}

impl Note {
    pub fn valid(&self, bank: &MidiSampleBank) -> bool {
        let Some(region) = bank
            .instruments()
            .get(self.instrument)
            .and_then(|instrument| instrument.regions.get(self.region))
        else {
            return false;
        };
        let clip = &bank.samples()[region.sample as usize];
        self.channel < 16
            && self.key <= 127
            && self.effective_key <= 127
            && region.keys.contains(self.effective_key)
            && self.position.is_finite()
            && self.position >= 0.0
            && (self.finished || self.position < clip.frames as f64)
            && (!self.wrapped || region.sample_options.loop_region.is_some())
            && self.velocity_gain.is_finite()
            && (0.0..=1.0).contains(&self.velocity_gain)
            && self
                .amplitude
                .valid(EnvelopeKind::Amplitude, self.age, self.released)
            && self
                .pitch
                .valid(EnvelopeKind::Pitch, self.age, self.released)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        channel: u8,
        key: u8,
        effective_key: u8,
        velocity: u8,
        instrument: usize,
        region: usize,
        serial: u64,
        art: MidiArticulation,
        rate: u32,
    ) -> Self {
        Self {
            channel,
            key,
            effective_key,
            instrument,
            region,
            serial,
            held: true,
            sostenuto: false,
            released: false,
            position: 0.0,
            wrapped: false,
            velocity_gain: (f32::from(velocity) / 127.0).powi(2),
            age: 0,
            amplitude: Envelope::new(
                art.amplitude,
                EnvelopeKind::Amplitude,
                effective_key,
                velocity,
                rate,
            ),
            pitch: Envelope::new(
                art.pitch,
                EnvelopeKind::Pitch,
                effective_key,
                velocity,
                rate,
            ),
            finished: false,
        }
    }

    pub fn release(&mut self, shutdown_frames: Option<f64>) {
        self.released = true;
        self.amplitude.release(shutdown_frames);
        self.pitch.release(shutdown_frames);
    }

    pub fn finished(&self) -> bool {
        self.finished || self.amplitude.finished()
    }
    pub fn level(&self) -> f32 {
        self.amplitude.value() * self.velocity_gain
    }

    pub fn advance(
        &mut self,
        bank: &MidiSampleBank,
        channel: &Channel,
        rate: u32,
        playback_rate: f32,
        frames: u64,
    ) {
        let instrument = &bank.instruments()[self.instrument];
        let region = &instrument.regions[self.region];
        let art = region.articulation.unwrap_or(instrument.articulation);
        let clip = &bank.samples()[region.sample as usize];
        let constant = art.pitch_envelope_cents == 0.0
            && art.lfo_pitch_cents == 0.0
            && (channel.modulation == 0 || art.mod_wheel_pitch_cents == 0.0);
        let ratio = constant.then(|| {
            self.ratio(
                region,
                &art,
                channel,
                [clip.sample_rate, rate],
                playback_rate,
                0.0,
            )
        });
        let looping = self.looping(region);
        for _ in 0..frames {
            if self.finished() {
                break;
            }
            if let Some(ratio) = ratio {
                self.advance_frame(ratio, clip.frames, looping);
            } else {
                self.sample(bank, channel, rate, playback_rate, None);
            }
        }
    }

    fn lfo(&self, art: &MidiArticulation, rate: u32) -> (f64, f64) {
        let elapsed = self.age as f64 / f64::from(rate) - f64::from(art.lfo_delay_seconds);
        let phase = (elapsed.max(0.0) * f64::from(art.lfo_hz)).fract() * std::f64::consts::TAU;
        if elapsed < 0.0 {
            (0.0, 0.0)
        } else {
            (phase.sin(), (1.0 - phase.cos()) * 0.5)
        }
    }

    fn ratio(
        &self,
        region: &MidiRegion,
        art: &MidiArticulation,
        channel: &Channel,
        rates: [u32; 2],
        playback_rate: f32,
        lfo_pitch: f64,
    ) -> f64 {
        let wheel = f64::from(channel.modulation) / 128.0;
        let key = if art.key_tracking {
            self.effective_key
        } else {
            // DLS disables the key-number connection; unity-note subtraction
            // remains part of the accumulated pitch calculation.
            0
        };
        let cents = (f64::from(key) - f64::from(region.sample_options.root_key)) * 100.0
            + f64::from(region.sample_options.fine_tune_cents)
            + channel.pitch_cents()
            + f64::from(self.pitch.value()) * f64::from(art.pitch_envelope_cents)
            + lfo_pitch
                * (f64::from(art.lfo_pitch_cents) + wheel * f64::from(art.mod_wheel_pitch_cents));
        f64::from(rates[0]) / f64::from(rates[1])
            * 2.0_f64.powf(cents / 1200.0)
            * f64::from(playback_rate)
    }

    fn looping(&self, region: &MidiRegion) -> Option<BufferedLoop> {
        region.sample_options.loop_region.map(|value| BufferedLoop {
            start: value.start_frame as usize,
            end: (value.start_frame + value.length_frames) as usize,
            wrapped: self.wrapped,
        })
    }

    pub fn sample(
        &mut self,
        bank: &MidiSampleBank,
        channel: &Channel,
        rate: u32,
        playback_rate: f32,
        scratch: Option<&mut ResampleScratch>,
    ) -> [f32; 2] {
        let instrument = &bank.instruments()[self.instrument];
        let region = &instrument.regions[self.region];
        let art = region.articulation.unwrap_or(instrument.articulation);
        let clip = &bank.samples()[region.sample as usize];
        let AudioClipData::Buffer(data) = &clip.data else {
            unreachable!("prepared PCM bank");
        };
        let (lfo_pitch, lfo_gain) = self.lfo(&art, rate);
        let ratio = self.ratio(
            region,
            &art,
            channel,
            [clip.sample_rate, rate],
            playback_rate,
            lfo_pitch,
        );
        let looping = self.looping(region);
        let stereo = scratch.map_or([0.0; 2], |scratch| {
            let mut stereo = buffered_frame(
                data,
                usize::from(clip.channels),
                self.position,
                ratio,
                looping,
                scratch,
            );
            let wheel = f64::from(channel.modulation) / 128.0;
            let db = f64::from(region.sample_options.gain_db)
                + lfo_gain
                    * (f64::from(art.lfo_gain_db) + wheel * f64::from(art.mod_wheel_gain_db));
            let gain = self.level() * channel.gain() * 10.0_f64.powf(db / 20.0) as f32;
            let pan = (f32::from(channel.pan) / 127.0 + art.pan * 0.5).clamp(0.0, 1.0);
            stereo[0] *= gain * (1.0 - pan).sqrt();
            stereo[1] *= gain * pan.sqrt();
            stereo
        });
        self.advance_frame(ratio, clip.frames, looping);
        stereo
    }

    fn advance_frame(&mut self, ratio: f64, frames: u64, looping: Option<BufferedLoop>) {
        self.position = acacia_audio_core::resample::snap_source_frame(self.position + ratio);
        if let Some(region) = looping {
            if self.position >= region.end as f64 {
                self.position = region.start as f64
                    + (self.position - region.start as f64)
                        .rem_euclid((region.end - region.start) as f64);
                self.wrapped = true;
            }
        } else if self.position >= frames as f64 {
            self.finished = true;
        }
        self.age = self.age.saturating_add(1);
        self.amplitude.advance();
        self.pitch.advance();
    }

    pub fn definition<'a>(&self, bank: &'a MidiSampleBank) -> &'a MidiRegion {
        &bank.instruments()[self.instrument].regions[self.region]
    }
}
