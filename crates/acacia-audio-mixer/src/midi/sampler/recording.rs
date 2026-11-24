use super::*;

use crate::midi::{
    bank::recording::{BorrowedBank, RecordedBank},
    decoder::recording::RecordedDecoder,
    file::{cursor::RecordedCursor, timeline::recording::BorrowedTimeline},
};

use queue::recording::{BorrowedPackets, RecordedQueue};

use serde::{Deserialize, Serialize, Serializer, ser::SerializeSeq};
#[cfg(feature = "test-support")]
pub mod bits;
#[cfg(not(feature = "test-support"))]
pub(super) mod bits;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedMidiSampler {
    bank: RecordedBank,
    cursor: Option<RecordedCursor>,
    decoder: RecordedDecoder,
    options: MidiSamplerOptions,
    rate: u32,
    elapsed: u64,
    keyed_off: bool,
    file_ended: bool,
    channels: [channel::Channel; 16],
    notes: Vec<Option<note::Note>>,
    static_priority: bool,
    counters: engine::Counters,
    master_gain: f32,
    serial: u64,
    queue: RecordedQueue,
}
test_access! {

#[derive(Serialize)]
pub(crate) struct BorrowedMidiSampler<'a> {
    bank: BorrowedBank<'a>,
    cursor: Option<RecordedCursor<BorrowedTimeline<'a>>>,
    decoder: RecordedDecoder<&'a [u8]>,
    options: MidiSamplerOptions,
    rate: u32,
    elapsed: u64,
    keyed_off: bool,
    file_ended: bool,
    channels: &'a [channel::Channel; 16],
    notes: Notes<'a>,
    static_priority: bool,
    counters: engine::Counters,
    master_gain: f32,
    serial: u64,
    queue: RecordedQueue<BorrowedPackets<'a>>,
}
}

struct Notes<'a>(&'a [engine::Slot]);

impl Serialize for Notes<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for slot in self.0 {
            sequence.serialize_element(&slot.note)?;
        }
        sequence.end()
    }
}

impl<'a> BorrowedMidiSampler<'a> {
    test_access! {
        pub(crate) fn capture(sampler: &'a Sampler) -> Self {
            let engine = &sampler.engine;
            Self {
                bank: BorrowedBank::capture(&engine.bank),
                cursor: sampler.cursor.as_ref().map(Cursor::recorded),
                decoder: sampler.decoder.recorded(),
                options: sampler.options,
                rate: engine.rate,
                elapsed: sampler.elapsed,
                keyed_off: sampler.keyed_off,
                file_ended: sampler.file_ended,
                channels: &engine.channels,
                notes: Notes(&engine.slots),
                static_priority: engine.static_priority,
                counters: engine.counters,
                master_gain: engine.master_gain,
                serial: engine.serial,
                queue: sampler.queue.recorded(),
            }
        }
    }

    pub(crate) fn without_pcm(&mut self) {
        self.bank.without_pcm();
    }
}

impl Sampler {
    test_access! {
        pub(crate) fn capture_bank(&self) -> &MidiSampleBank {
            &self.engine.bank
        }
    }
}

impl RecordedMidiSampler {
    pub(crate) fn sample_rate(&self) -> u32 {
        self.rate
    }

    pub(crate) fn restore_pcm(&mut self, bank: &MidiSampleBank) -> bool {
        self.bank.restore_pcm(bank)
    }
    test_access! {

        pub(crate) fn validate(&self, rate: u32) -> Result<(), AudioError> {
            self.options.validate()?;
            if self.rate != rate
                || rate == 0
                || self.notes.len() != usize::from(self.options.max_voices)
                || !self.master_gain.is_finite()
                || !(0.0..=1.0).contains(&self.master_gain)
                || self.channels.iter().any(|channel| !channel.valid())
            {
                return Err(invalid("invalid recorded MIDI sampler state"));
            }
            Ok(())
        }
    }

    test_access! {

        pub(crate) fn prepare(
            self,
            rate: u32,
            schedule: &mut acacia_audio_clock::clock::deadline::ReplaySchedule,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<Box<Sampler>, AudioError> {
            self.validate(rate)?;
            let bank = self.bank.prepare(memory)?;
            let cursor = self
                .cursor
                .map(|cursor| cursor.prepare(self.elapsed, self.keyed_off, memory))
                .transpose()?;
            if cursor
                .as_ref()
                .is_some_and(|cursor| cursor.looping != self.options.looping)
                || (self.file_ended && cursor.as_ref().is_none_or(|cursor| !cursor.finished()))
                || self.notes.iter().flatten().any(|note| !note.valid(&bank))
            {
                return Err(invalid("invalid recorded MIDI file or note state"));
            }
            let mut sampler = Sampler::new(
                memory,
                bank,
                cursor.as_ref().map(|cursor| cursor.timeline.clone()),
                rate,
                self.options,
            )?;
            sampler.cursor = cursor;
            self.decoder.restore(&mut sampler.decoder)?;
            self.queue
                .restore(&mut sampler.queue, self.options, schedule, memory)?;
            if (self.file_ended || self.keyed_off) && sampler.queue.pending != 0 {
                return Err(invalid("ended sampler retains live MIDI input"));
            }
            sampler.elapsed = self.elapsed;
            sampler.keyed_off = self.keyed_off;
            sampler.file_ended = self.file_ended;
            sampler.engine.channels = self.channels;
            sampler.engine.static_priority = self.static_priority;
            sampler.engine.counters = self.counters;
            sampler.engine.master_gain = self.master_gain;
            sampler.engine.serial = self.serial;
            for (slot, note) in sampler.engine.slots.iter_mut().zip(self.notes) {
                slot.note = note;
            }
            sampler.publish();
            Ok(sampler)
        }
    }
}
