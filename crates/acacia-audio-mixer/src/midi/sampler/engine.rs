use super::{channel::Channel, note::Note};
use crate::MidiSampleBank;
use acacia_audio_core::AudioError;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::resample::ResampleScratch;
test_access! {

pub(super) struct Slot {
    pub note: Option<Note>,
    scratch: ResampleScratch,
}
}

test_access! {

#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Counters {
    pub messages: u64,
    pub unsupported: u64,
    pub stolen: u64,
    pub dropped: u64,
    pub unmapped: u64,
}
}

test_access! {

pub(super) struct Engine {
    pub bank: MidiSampleBank,
    pub channels: [Channel; 16],
    pub slots: acacia_audio_core::memory::buffer::DspBuffer<Slot>,
    pub rate: u32,
    pub drum_channels: u16,
    pub static_priority: bool,
    pub counters: Counters,
    pub master_gain: f32,
    pub serial: u64,
    pub device_id: u8,
    _scratch_storage: acacia_audio_core::memory::MemoryReservation,
}
}

impl Engine {
    pub fn new(
        memory: &acacia_audio_core::AudioMemory,
        bank: MidiSampleBank,
        rate: u32,
        voices: u16,
        drum_channels: u16,
        device_id: u8,
    ) -> Result<Self, AudioError> {
        if rate == 0 || !(1..=256).contains(&voices) || device_id > 126 {
            return Err(super::invalid(
                "sampler needs a positive rate, 1..=256 voices and device ID 0..=126",
            ));
        }
        let scratch_storage = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            u64::from(voices) * ResampleScratch::storage_bytes() as u64,
        )?;
        let slots = acacia_audio_core::memory::buffer::DspBuffer::try_from_fn(
            usize::from(voices),
            memory,
            |_| {
                Ok(Slot {
                    note: None,
                    scratch: ResampleScratch::new(memory)?,
                })
            },
        )?;
        Ok(Self {
            bank,
            channels: [Channel::default(); 16],
            slots,
            rate,
            drum_channels,
            static_priority: true,
            counters: Counters::default(),
            master_gain: 1.0,
            serial: 0,
            device_id,
            _scratch_storage: scratch_storage,
        })
    }

    pub fn reset(&mut self) {
        for slot in &mut self.slots {
            slot.note = None;
        }
        self.channels.fill(Channel::default());
        self.master_gain = 1.0;
        self.static_priority = true;
    }

    pub fn all_off(&mut self) {
        for channel in &mut self.channels {
            channel.sustain = false;
            channel.sostenuto = false;
        }
        for slot in &mut self.slots {
            if let Some(note) = &mut slot.note {
                note.held = false;
                note.release(None);
            }
        }
    }

    pub fn active(&self) -> u32 {
        self.slots
            .iter()
            .filter(|slot| slot.note.as_ref().is_some_and(|note| !note.finished()))
            .count() as u32
    }

    /// Messages are complete and validated by the shared wire decoder or file parser.
    pub fn message(&mut self, bytes: &[u8]) {
        self.counters.messages = self.counters.messages.saturating_add(1);
        let status = bytes[0];
        let channel = usize::from(status & 15);
        match status {
            0x80..=0x8f => self.note_off(channel, bytes[1]),
            0x90..=0x9f if bytes[2] == 0 => self.note_off(channel, bytes[1]),
            0x90..=0x9f => self.note_on(channel, bytes[1], bytes[2]),
            0xb0..=0xbf => self.control(channel, bytes[1], bytes[2]),
            0xc0..=0xcf => {
                self.channels[channel].bank = self.channels[channel].pending_bank;
                self.channels[channel].program = bytes[1];
            }
            0xe0..=0xef => {
                self.channels[channel].pitch_bend = u16::from(bytes[1]) + u16::from(bytes[2]) * 128
            }
            0xf0 => self.sysex(bytes),
            0xff => self.reset(),
            0xf8 | 0xfa..=0xfc | 0xfe => {}
            _ => self.counters.unsupported = self.counters.unsupported.saturating_add(1),
        }
    }

    pub fn advance(&mut self, frames: u64, playback_rate: f32) {
        if frames == 0 {
            return;
        }
        for slot in &mut self.slots {
            if let Some(note) = &mut slot.note {
                note.advance(
                    &self.bank,
                    &self.channels[usize::from(note.channel)],
                    self.rate,
                    playback_rate,
                    frames,
                );
                if note.finished() {
                    slot.note = None;
                }
            }
        }
    }

    pub fn sample(&mut self, playback_rate: f32) -> [f32; 2] {
        let mut result = [0.0; 2];
        for slot in &mut self.slots {
            let Some(note) = &mut slot.note else {
                continue;
            };
            if note.finished() {
                slot.note = None;
                continue;
            }
            let value = note.sample(
                &self.bank,
                &self.channels[usize::from(note.channel)],
                self.rate,
                playback_rate,
                Some(&mut slot.scratch),
            );
            result[0] += value[0];
            result[1] += value[1];
            if note.finished() {
                slot.note = None;
            }
        }
        [result[0] * self.master_gain, result[1] * self.master_gain]
    }

    fn note_on(&mut self, channel: usize, key: u8, velocity: u8) {
        let state = self.channels[channel];
        let drums = self.drum_channels & (1 << channel) != 0;
        let effective_key = i16::from(key)
            + if drums {
                0
            } else {
                i16::from(state.coarse_tune) - 64
            };
        let Ok(effective_key) = u8::try_from(effective_key)
            .ok()
            .filter(|key| *key <= 127)
            .ok_or(())
        else {
            self.counters.unmapped = self.counters.unmapped.saturating_add(1);
            return;
        };
        let Ok(instrument) = self
            .bank
            .instruments()
            .binary_search_by_key(&(drums, state.bank, state.program), |value| {
                (value.drums, value.bank, value.program)
            })
        else {
            self.counters.unmapped = self.counters.unmapped.saturating_add(1);
            return;
        };
        self.serial = self.serial.wrapping_add(1);
        let mut matched = false;
        for region in 0..self.bank.instruments()[instrument].regions.len() {
            let definition = &self.bank.instruments()[instrument].regions[region];
            if !definition.keys.contains(effective_key) || !definition.velocities.contains(velocity)
            {
                continue;
            }
            matched = true;
            let group = definition.key_group;
            let nonexclusive = definition.self_non_exclusive;
            let art = definition
                .articulation
                .unwrap_or(self.bank.instruments()[instrument].articulation);
            for slot in &mut self.slots {
                if let Some(note) = &mut slot.note
                    && note.channel as usize == channel
                    && note.serial != self.serial
                    && ((!nonexclusive && note.key == key)
                        || (group != 0
                            && note.instrument == instrument
                            && note.definition(&self.bank).key_group == group))
                {
                    note.held = false;
                    note.release(Some(f64::from(self.rate) * 0.015));
                }
            }
            let Some(slot) = self.choose_slot(channel as u8) else {
                self.counters.dropped = self.counters.dropped.saturating_add(1);
                continue;
            };
            if self.slots[slot]
                .note
                .as_ref()
                .is_some_and(|note| !note.finished())
            {
                self.counters.stolen = self.counters.stolen.saturating_add(1);
            }
            self.slots[slot].note = Some(Note::new(
                channel as u8,
                key,
                effective_key,
                velocity,
                instrument,
                region,
                self.serial,
                art,
                self.rate,
            ));
        }
        if !matched {
            self.counters.unmapped = self.counters.unmapped.saturating_add(1);
        }
    }

    fn choose_slot(&self, channel: u8) -> Option<usize> {
        if let Some(index) = self
            .slots
            .iter()
            .position(|slot| slot.note.as_ref().is_none_or(Note::finished))
        {
            return Some(index);
        }
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| {
                let note = slot.note.as_ref()?;
                (note.serial != self.serial
                    && (!self.static_priority || priority(note.channel) >= priority(channel)))
                .then_some((index, note))
            })
            .max_by(|(_, a), (_, b)| {
                let rank = |note: &Note| {
                    if self.static_priority {
                        priority(note.channel)
                    } else {
                        0
                    }
                };
                rank(a)
                    .cmp(&rank(b))
                    .then(a.released.cmp(&b.released))
                    .then_with(|| b.level().total_cmp(&a.level()))
                    .then_with(|| {
                        self.serial
                            .wrapping_sub(a.serial)
                            .cmp(&self.serial.wrapping_sub(b.serial))
                    })
            })
            .map(|(index, _)| index)
    }

    fn note_off(&mut self, channel: usize, key: u8) {
        for slot in &mut self.slots {
            if let Some(note) = &mut slot.note
                && usize::from(note.channel) == channel
                && note.key == key
            {
                note.held = false;
                if !self.channels[channel].sustain && !note.sostenuto {
                    note.release(None);
                }
            }
        }
    }

    fn release_pedals(&mut self, channel: usize) {
        for slot in &mut self.slots {
            if let Some(note) = &mut slot.note
                && usize::from(note.channel) == channel
            {
                if !self.channels[channel].sostenuto {
                    note.sostenuto = false;
                }
                if !note.held && !self.channels[channel].sustain && !note.sostenuto {
                    note.release(None);
                }
            }
        }
    }
    test_access! {

        fn control(&mut self, channel: usize, controller: u8, value: u8) {
            let state = &mut self.channels[channel];
            match controller {
                0 => state.pending_bank = u16::from(value) * 128 + (state.pending_bank & 127),
                32 => state.pending_bank = (state.pending_bank & !127) + u16::from(value),
                1 => state.modulation = value,
                7 => state.volume = value,
                10 => state.pan = value,
                11 => state.expression = value,
                6 | 38 | 96 | 97 => state.data_entry(controller, value),
                100 => {
                    state.rpn = (state.rpn & !127) + u16::from(value);
                    state.nrpn_selected = false;
                }
                101 => {
                    state.rpn = u16::from(value) * 128 + (state.rpn & 127);
                    state.nrpn_selected = false;
                }
                98 | 99 => state.nrpn_selected = true,
                64 => {
                    state.sustain = value >= 64;
                    self.release_pedals(channel);
                }
                66 => {
                    let pressed = value >= 64;
                    if pressed && !state.sostenuto {
                        for slot in &mut self.slots {
                            if let Some(note) = &mut slot.note
                                && usize::from(note.channel) == channel
                                && note.held
                            {
                                note.sostenuto = true;
                            }
                        }
                    }
                    state.sostenuto = pressed;
                    self.release_pedals(channel);
                }
                120 => {
                    for slot in &mut self.slots {
                        if slot
                            .note
                            .as_ref()
                            .is_some_and(|note| usize::from(note.channel) == channel)
                        {
                            slot.note = None;
                        }
                    }
                }
                121 => {
                    state.reset_controllers(value == 127);
                    self.release_pedals(channel);
                }
                123 => {
                    for slot in &mut self.slots {
                        if let Some(note) = &mut slot.note
                            && usize::from(note.channel) == channel
                        {
                            note.held = false;
                        }
                    }
                    self.release_pedals(channel);
                }
                _ => self.counters.unsupported = self.counters.unsupported.saturating_add(1),
            }
        }
    }

    fn sysex(&mut self, bytes: &[u8]) {
        if bytes.len() < 6 || ![self.device_id, 127].contains(&bytes[2]) {
            return;
        }
        match bytes {
            [0xf0, 0x7e, _, 9, 1, 0xf7] | [0xf0, 0x7e, _, 0x0a, 1, 0xf7] => self.reset(),
            [0xf0, 0x7e, _, 0x0a, 3, 0xf7] => self.static_priority = false,
            [0xf0, 0x7e, _, 0x0a, 4, 0xf7] => self.static_priority = true,
            [0xf0, 0x7f, _, 4, 1, lo, hi, 0xf7] => {
                self.master_gain = f32::from(u16::from(*lo) + u16::from(*hi) * 128) / 16383.0
            }
            _ => self.counters.unsupported = self.counters.unsupported.saturating_add(1),
        }
    }
}

fn priority(channel: u8) -> u8 {
    if channel == 9 {
        0
    } else if channel < 9 {
        channel + 1
    } else {
        channel
    }
}
