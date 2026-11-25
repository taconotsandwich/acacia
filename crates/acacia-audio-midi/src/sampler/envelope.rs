use crate::MidiEnvelope;
test_access! {

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) enum EnvelopeKind {
    Amplitude,
    Pitch,
}
}

test_access! {

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(super) struct Envelope {
    kind: EnvelopeKind,
    age: u64,
    #[serde(rename = "attack_bits", with = "super::recording::bits")]
    attack: f64,
    #[serde(rename = "decay_bits", with = "super::recording::bits")]
    decay: f64,
    #[serde(rename = "sustain_bits", with = "super::recording::bits")]
    sustain: f64,
    #[serde(rename = "release_bits", with = "super::recording::bits")]
    release: f64,
    #[serde(rename = "released_bits", with = "super::recording::bits::release")]
    released: Option<(u64, f64)>,
}
}

impl Envelope {
    pub fn valid(&self, kind: EnvelopeKind, age: u64, released: bool) -> bool {
        self.kind == kind
            && self.age == age
            && [self.attack, self.decay, self.release]
                .iter()
                .all(|value| value.is_finite() && *value >= 0.0)
            && self.sustain.is_finite()
            && (0.0..=1.0).contains(&self.sustain)
            && self.released.is_some() == released
            && self.released.is_none_or(|(at, level)| {
                at <= self.age && level.is_finite() && (0.0..=1.0).contains(&level)
            })
    }

    pub fn new(value: MidiEnvelope, kind: EnvelopeKind, key: u8, velocity: u8, rate: u32) -> Self {
        let scaled = |seconds: f32, cents: f32, input: u8| {
            f64::from(seconds)
                * f64::from(rate)
                * 2.0_f64.powf(f64::from(cents) * f64::from(input) / (128.0 * 1200.0))
        };
        Self {
            kind,
            age: 0,
            attack: scaled(value.attack_seconds, value.velocity_attack_cents, velocity),
            decay: scaled(value.decay_seconds, value.key_decay_cents, key),
            sustain: f64::from(value.sustain),
            release: f64::from(value.release_seconds) * f64::from(rate),
            released: None,
        }
    }

    fn held(&self) -> (f64, bool) {
        let age = self.age as f64;
        if self.attack > 0.0 && age < self.attack {
            return (age / self.attack, true);
        }
        if self.age == 0 {
            return (1.0, false);
        }
        if self.decay == 0.0 {
            return (self.sustain, false);
        }
        (
            (1.0 - (age - self.attack) / self.decay).max(self.sustain),
            false,
        )
    }

    fn level(&self) -> (f64, bool) {
        if let Some((at, level)) = self.released {
            let value = if self.release == 0.0 {
                0.0
            } else {
                (level - self.age.saturating_sub(at) as f64 / self.release).max(0.0)
            };
            (value, false)
        } else {
            self.held()
        }
    }

    pub fn value(&self) -> f32 {
        let (level, attack) = self.level();
        if level <= 0.0 {
            return 0.0;
        }
        match self.kind {
            EnvelopeKind::Amplitude if !attack => 10.0_f64.powf((level - 1.0) * 96.0 / 20.0) as f32,
            _ => level as f32,
        }
    }

    pub fn advance(&mut self) {
        self.age = self.age.saturating_add(1);
    }

    pub fn release(&mut self, shutdown_frames: Option<f64>) {
        if self.released.is_some() && shutdown_frames.is_none() {
            return;
        }
        let (mut value, attack) = self.level();
        if attack && matches!(self.kind, EnvelopeKind::Amplitude) {
            value = if value <= 0.0 {
                0.0
            } else {
                (1.0 + 20.0 * value.log10() / 96.0).max(0.0)
            };
        }
        if let Some(frames) = shutdown_frames {
            self.release = self.release.min(frames);
        }
        self.released = Some((self.age, value));
    }

    pub fn finished(&self) -> bool {
        let (level, attack) = self.level();
        !attack && level <= 0.0
    }
}
