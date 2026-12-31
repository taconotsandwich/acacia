//! What the voices, the C ABI and the editor need of the MIDI types. Games
//! cannot name this module.

use acacia_audio_core::AudioClip;

use crate::file::{MidiFile, MidiFileTimedEvent, MidiFileTimeline, MidiFileTrack};
use crate::{MidiInstrument, MidiSampleBank};

pub fn bank_samples(bank: &MidiSampleBank) -> &[AudioClip] {
    bank.samples()
}

pub fn bank_instruments(bank: &MidiSampleBank) -> &[MidiInstrument] {
    bank.instruments()
}

/// Whether two banks are the same loaded one.
pub fn banks_share_storage(left: &MidiSampleBank, right: &MidiSampleBank) -> bool {
    left.shares_storage(right)
}

pub fn file_tracks(file: &MidiFile) -> &[MidiFileTrack] {
    &file.tracks
}

/// Every event in playing order.
pub fn timeline_events(timeline: &MidiFileTimeline) -> impl ExactSizeIterator<Item = MidiFileTimedEvent<'_>> {
    timeline.events()
}
