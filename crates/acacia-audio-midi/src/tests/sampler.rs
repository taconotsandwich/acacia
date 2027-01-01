use super::*;
use crate::{
    MidiArticulation, MidiBankOptions, MidiEnvelope, MidiFile, MidiFileOptions, MidiInstrument, MidiKeyRange,
    MidiMessage, MidiQueueOptions, MidiRegion, MidiSampleOptions,
};
use acacia_audio_clock::clock::deadline::ReplaySchedule;
use acacia_audio_clock::{AudioScheduledTime, DspClock};
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioClip, AudioMemory};
use acacia_benchmark_support::midi_file_fixture::smf;
use envelope::{Envelope, EnvelopeKind};
use recording::{BorrowedMidiSampler, RecordedMidiSampler};
use std::sync::Arc;

const RATE: u32 = 1000;
const PCM: f32 = 0.5;

fn bank(articulation: MidiArticulation) -> MidiSampleBank {
    MidiSampleBank::new(
        &AudioMemory::default(),
        vec![AudioClip::buffered(Arc::from(vec![PCM; 4000]), RATE, 1, 4000, 4.0)],
        vec![MidiInstrument {
            bank: 0,
            program: 0,
            drums: false,
            name: "constant".into(),
            regions: vec![MidiRegion {
                keys: MidiKeyRange::default(),
                velocities: MidiKeyRange::default(),
                sample: 0,
                sample_options: MidiSampleOptions::default(),
                key_group: 0,
                self_non_exclusive: false,
                articulation: None,
            }],
            articulation,
        }],
        MidiBankOptions::default(),
    )
    .unwrap()
}

fn sampler(
    articulation: MidiArticulation,
    timeline: Option<MidiFileTimeline>,
    options: MidiSamplerOptions,
) -> Box<Sampler> {
    Sampler::new(&AudioMemory::default(), bank(articulation), timeline, RATE, options).unwrap()
}

fn live(articulation: MidiArticulation) -> Box<Sampler> {
    sampler(articulation, None, MidiSamplerOptions::default())
}

/// A note-on at 0.5 s and its note-off at 1 s, at the default tempo.
fn file_timeline() -> MidiFileTimeline {
    let bytes = smf(0, 96, &[&[96, 0x90, 60, 127, 96, 0x80, 60, 0, 0, 0xff, 0x2f, 0]]);
    MidiFile::parse(&AudioMemory::default(), &bytes, MidiFileOptions::default())
        .unwrap()
        .create_timeline(0, RATE)
        .unwrap()
}

fn send(sampler: &mut Sampler, messages: &[&[u8]]) {
    for message in messages {
        sampler.engine.message(message);
    }
}

fn render(sampler: &mut Sampler, frames: usize) -> Vec<[f32; 2]> {
    (0..frames)
        .map(|_| {
            let now = sampler.elapsed();
            sampler.sample(now, 1.0)
        })
        .collect()
}

fn slot(sampler: &Sampler, index: usize) -> note::Note {
    sampler.engine.slots[index].note.expect("a note in the slot")
}

fn latest(sampler: &Sampler) -> note::Note {
    sampler
        .engine
        .slots
        .iter()
        .filter_map(|slot| slot.note)
        .max_by_key(|note| note.serial)
        .expect("a started note")
}

fn recorded(sampler: &Sampler) -> serde_json::Value {
    serde_json::to_value(BorrowedMidiSampler::capture(sampler)).unwrap()
}

fn prepare(saved: RecordedMidiSampler) -> Result<Box<Sampler>, AudioError> {
    let memory = AudioMemory::default();
    let mut schedule = ReplaySchedule::new(Arc::new(DspClock::new(RATE)), &memory);
    saved.prepare(RATE, &mut schedule, &memory)
}

fn restore(sampler: &Sampler) -> Result<Box<Sampler>, AudioError> {
    prepare(serde_json::from_value(recorded(sampler)).unwrap())
}

#[test]
fn file_events_wait_for_their_sample() {
    let mut sampler = sampler(
        MidiArticulation::default(),
        Some(file_timeline()),
        MidiSamplerOptions::default(),
    );
    let frames = render(&mut sampler, 1001);
    assert!(frames[..500].iter().all(|frame| *frame == [0.0; 2]));
    assert!(frames[500..1000].iter().all(|frame| frame[0] > 0.0 && frame[1] > 0.0));
    assert_eq!(frames[1000], [0.0; 2]);
    assert!(sampler.finished());
}

#[test]
fn a_restored_file_sampler_plays_from_its_first_event() {
    let mut sampler = sampler(
        MidiArticulation::default(),
        Some(file_timeline()),
        MidiSamplerOptions::default(),
    );
    let mut restored = restore(&sampler).unwrap();
    let expected = render(&mut sampler, 1001);
    assert_eq!(render(&mut restored, 1001), expected);
    assert!(expected[500][0] > 0.0);
}

#[test]
fn restoring_keeps_live_input_that_fills_the_queue_byte_budget() {
    let mut sampler = sampler(
        MidiArticulation::default(),
        None,
        MidiSamplerOptions {
            queue: MidiQueueOptions {
                capacity: 2,
                max_bytes: 6,
            },
            ..Default::default()
        },
    );
    for key in [60, 64] {
        let message = MidiMessage::new(&[0x90, key, 127]).unwrap();
        let packet = queue::Packet::new(message, AudioScheduledTime::DspSample(10), &AudioMemory::default()).unwrap();
        assert!(sampler.enqueue(packet).is_ok());
    }
    let mut restored = restore(&sampler).unwrap();
    assert_eq!(restored.queue.pending, 2);
    let expected = render(&mut sampler, 20);
    assert_eq!(render(&mut restored, 20), expected);
    assert_eq!(sampler.engine.active(), 2);
}

#[test]
fn restoring_refuses_note_slots_that_disagree_with_the_voice_count() {
    let sampler = live(MidiArticulation::default());
    let saved: RecordedMidiSampler = serde_json::from_value(recorded(&sampler)).unwrap();
    assert!(saved.validate(RATE).is_ok());
    let mut extra = recorded(&sampler);
    extra["notes"].as_array_mut().unwrap().push(serde_json::Value::Null);
    let saved: RecordedMidiSampler = serde_json::from_value(extra).unwrap();
    assert!(saved.validate(RATE).is_err());
    assert!(prepare(saved).is_err());
}

#[test]
fn coarse_tuning_data_entry_moves_the_played_key() {
    let mut sampler = live(MidiArticulation::default());
    send(
        &mut sampler,
        &[&[0xb0, 101, 0], &[0xb0, 100, 2], &[0xb0, 96, 0], &[0x90, 60, 127]],
    );
    assert_eq!(latest(&sampler).effective_key, 61);
    send(&mut sampler, &[&[0xb0, 6, 52], &[0x90, 60, 127]]);
    assert_eq!(latest(&sampler).effective_key, 48);
    send(&mut sampler, &[&[0xb0, 97, 0], &[0x90, 60, 127]]);
    assert_eq!(latest(&sampler).effective_key, 47);
    assert_eq!(sampler.engine.counters.unmapped, 0);
}

#[test]
fn a_note_on_chokes_only_an_earlier_note_of_the_same_key() {
    let mut sampler = live(MidiArticulation {
        amplitude: MidiEnvelope {
            release_seconds: 1.0,
            ..Default::default()
        },
        ..Default::default()
    });
    send(&mut sampler, &[&[0x90, 60, 127], &[0x90, 62, 127]]);
    assert!(!slot(&sampler, 0).released);
    assert!(!slot(&sampler, 1).released);
    send(&mut sampler, &[&[0x90, 62, 127]]);
    assert!(!slot(&sampler, 0).released);
    assert!(slot(&sampler, 1).released);
    assert_eq!(slot(&sampler, 2).key, 62);
    assert!(!slot(&sampler, 2).released);
}

#[test]
fn the_sostenuto_pedal_holds_only_notes_down_when_it_is_pressed() {
    let mut sampler = live(MidiArticulation::default());
    send(
        &mut sampler,
        &[
            &[0x90, 60, 127],
            &[0xb0, 66, 127],
            &[0x90, 62, 127],
            &[0x80, 60, 0],
            &[0x80, 62, 0],
        ],
    );
    assert_eq!(sampler.engine.active(), 1);
    assert_eq!(slot(&sampler, 0).key, 60);
    assert!(!slot(&sampler, 0).released);
    send(&mut sampler, &[&[0xb0, 66, 0]]);
    assert_eq!(sampler.engine.active(), 0);
}

#[test]
fn the_sustain_pedal_holds_released_keys_from_value_64() {
    let mut sampler = live(MidiArticulation::default());
    send(&mut sampler, &[&[0x90, 60, 127], &[0xb0, 64, 64], &[0x80, 60, 0]]);
    assert_eq!(sampler.engine.active(), 1);
    assert!(!slot(&sampler, 0).held);
    assert!(!slot(&sampler, 0).released);
    send(&mut sampler, &[&[0xb0, 64, 63]]);
    assert_eq!(sampler.engine.active(), 0);
}

#[test]
fn a_released_envelope_falls_linearly_from_its_level_over_the_release_time() {
    let mut envelope = Envelope::new(
        MidiEnvelope {
            release_seconds: 0.125,
            ..Default::default()
        },
        EnvelopeKind::Amplitude,
        60,
        127,
        RATE,
    );
    for _ in 0..10 {
        envelope.advance();
    }
    assert_eq!(envelope.value(), 1.0);
    envelope.release(None);
    for _ in 0..50 {
        envelope.advance();
    }
    // 50 of 125 release frames leave 0.6 of the 96 dB range.
    assert!((envelope.value() - 10.0_f32.powf(-0.4 * 96.0 / 20.0)).abs() < 1e-8);
    assert!(!envelope.finished());
    for _ in 0..75 {
        envelope.advance();
    }
    assert_eq!(envelope.value(), 0.0);
    assert!(envelope.finished());
}

#[test]
fn seeking_advances_a_modulated_note_exactly_like_rendering_it() {
    let articulation = MidiArticulation {
        lfo_pitch_cents: 1200.0,
        lfo_delay_seconds: 0.0,
        ..Default::default()
    };
    let mut rendered = live(articulation);
    let mut advanced = live(articulation);
    send(&mut rendered, &[&[0x90, 60, 127]]);
    send(&mut advanced, &[&[0x90, 60, 127]]);
    render(&mut rendered, 300);
    advanced.engine.advance(300, 1.0);
    let position = slot(&rendered, 0).position;
    assert_ne!(position, 300.0);
    assert_eq!(slot(&advanced, 0).position.to_bits(), position.to_bits());
}

#[test]
fn the_lfo_bends_pitch_only_after_its_delay() {
    let mut sampler = live(MidiArticulation {
        lfo_pitch_cents: 1200.0,
        lfo_delay_seconds: 0.5,
        lfo_hz: 1.0,
        ..Default::default()
    });
    send(&mut sampler, &[&[0x90, 60, 127]]);
    render(&mut sampler, 400);
    assert_eq!(slot(&sampler, 0).position, 400.0);
    render(&mut sampler, 250);
    assert!(slot(&sampler, 0).position > 660.0);
}

#[test]
fn the_mod_wheel_scales_the_lfo_gain_depth() {
    let articulation = MidiArticulation {
        lfo_hz: 1.0,
        lfo_delay_seconds: 0.0,
        mod_wheel_gain_db: 12.0,
        ..Default::default()
    };
    let mut still = live(articulation);
    let mut wheeled = live(articulation);
    send(&mut still, &[&[0x90, 60, 127]]);
    send(&mut wheeled, &[&[0xb0, 1, 64], &[0x90, 60, 127]]);
    // Half a 1 Hz cycle in, the LFO gain is at its full depth.
    let still = render(&mut still, 501)[500];
    let wheeled = render(&mut wheeled, 501)[500];
    let expected = 10.0_f32.powf(0.5 * 12.0 / 20.0);
    assert!((wheeled[0] / still[0] - expected).abs() < 1e-5);
    assert!((wheeled[1] / still[1] - expected).abs() < 1e-5);
}

#[test]
fn channel_pan_splits_the_note_with_equal_power() {
    let gain = PCM * (100.0_f32 / 127.0).powi(2);
    for (pan, left, right) in [
        (0, gain, 0.0),
        (64, gain * (63.0_f32 / 127.0).sqrt(), gain * (64.0_f32 / 127.0).sqrt()),
        (127, 0.0, gain),
    ] {
        let mut sampler = live(MidiArticulation::default());
        send(&mut sampler, &[&[0xb0, 10, pan], &[0x90, 60, 127]]);
        let frame = render(&mut sampler, 1)[0];
        assert!((frame[0] - left).abs() < 1e-6, "pan {pan}: {frame:?}");
        assert!((frame[1] - right).abs() < 1e-6, "pan {pan}: {frame:?}");
    }
}
