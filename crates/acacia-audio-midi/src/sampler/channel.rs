test_access! {#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(super) struct Channel {
    pub bank: u16,
    pub pending_bank: u16,
    pub program: u8,
    pub volume: u8,
    pub expression: u8,
    pub pan: u8,
    pub modulation: u8,
    pub sustain: bool,
    pub sostenuto: bool,
    pub pitch_bend: u16,
    pub bend_semitones: u8,
    pub bend_cents: u8,
    pub fine_tune: u16,
    pub coarse_tune: u8,
    pub rpn: u16,
    pub nrpn_selected: bool,
}
}

impl Default for Channel {
    fn default() -> Self {
        Self {
            bank: 0,
            pending_bank: 0,
            program: 0,
            volume: 100,
            expression: 127,
            pan: 64,
            modulation: 0,
            sustain: false,
            sostenuto: false,
            pitch_bend: 8192,
            bend_semitones: 2,
            bend_cents: 0,
            fine_tune: 8192,
            coarse_tune: 64,
            rpn: 16383,
            nrpn_selected: false,
        }
    }
}

impl Channel {
    pub fn valid(&self) -> bool {
        [
            self.bank,
            self.pending_bank,
            self.pitch_bend,
            self.fine_tune,
            self.rpn,
        ]
        .iter()
        .all(|value| *value <= 16383)
            && [
                self.program,
                self.volume,
                self.expression,
                self.pan,
                self.modulation,
                self.bend_semitones,
                self.bend_cents,
                self.coarse_tune,
            ]
            .iter()
            .all(|value| *value <= 127)
    }

    pub fn reset_controllers(&mut self, all: bool) {
        let old = *self;
        *self = Self::default();
        self.bank = old.bank;
        self.pending_bank = old.pending_bank;
        self.program = old.program;
        if !all {
            self.volume = old.volume;
            self.pan = old.pan;
        }
    }

    pub fn pitch_cents(&self) -> f64 {
        let bend = (f64::from(self.pitch_bend) - 8192.0) / 8192.0;
        bend * (f64::from(self.bend_semitones) * 100.0 + f64::from(self.bend_cents))
            + (f64::from(self.fine_tune) - 8192.0) * 100.0 / 8192.0
    }

    pub fn gain(&self) -> f32 {
        (f32::from(self.volume) * f32::from(self.expression) / (127.0 * 127.0)).powi(2)
    }

    pub fn data_entry(&mut self, controller: u8, value: u8) {
        if self.nrpn_selected {
            return;
        }
        let mut data = match self.rpn {
            0 => u16::from(self.bend_semitones) * 128 + u16::from(self.bend_cents),
            1 => self.fine_tune,
            2 => u16::from(self.coarse_tune) * 128,
            _ => return,
        };
        data = match controller {
            6 => u16::from(value) * 128 + (data & 127),
            38 => (data & !127) + u16::from(value),
            96 => data
                .saturating_add(if self.rpn == 2 { 128 } else { 1 })
                .min(16383),
            97 => data.saturating_sub(if self.rpn == 2 { 128 } else { 1 }),
            _ => return,
        };
        match self.rpn {
            0 => {
                self.bend_semitones = (data >> 7) as u8;
                self.bend_cents = (data & 127) as u8;
            }
            1 => self.fine_tune = data,
            2 => self.coarse_tune = (data >> 7) as u8,
            _ => unreachable!(),
        }
    }
}
