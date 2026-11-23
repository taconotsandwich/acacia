use super::*;
use acacia_audio_mixer::midi::bank::MidiArticulation;
use acacia_audio_mixer::midi::bank::MidiEnvelope;
#[cfg(test)]
use acacia_audio_mixer::midi::bank::MidiSampleBank;
use acacia_audio_mixer::midi::bank::MidiSampleLoop;
#[cfg(test)]
use acacia_audio_mixer::midi::file::MidiFileTimeline;
use acacia_audio_mixer::midi::sampler::recording::BorrowedMidiSampler;
use acacia_audio_mixer::sampler::SamplerInternal;
use std::collections::BTreeSet;

fn source(articulation: MidiArticulation, looped: bool) -> MidiSampleBank {
    let sample = AudioClip::buffered(
        (0..257)
            .map(|index| (index as f32 * 0.173).sin() * 0.25)
            .collect::<Vec<_>>()
            .into(),
        44100,
        1,
        257,
        257.0 / 44100.0,
    );
    let mut instrument = bank(vec![region()], articulation).instruments()[0].clone();
    instrument.regions[0].sample_options.loop_region = looped.then_some(MidiSampleLoop {
        start_frame: 13,
        length_frames: 239,
    });
    let mut other = instrument.clone();
    other.program = 1;
    other.regions[0].sample_options.fine_tune_cents = -17.31;
    MidiSampleBank::new(
        &acacia_audio_core::AudioMemory::default(),
        vec![sample],
        vec![instrument, other],
        Default::default(),
    )
    .unwrap()
}

fn file() -> MidiFileTimeline {
    timeline(
        &[
            0, 0xb0, 7, 127, 0, 0xb0, 10, 16, 0, 0x90, 62, 90, 1, 0xb0, 64, 127, 0, 0x80, 62, 0, 1,
            0xe0, 0, 0x50, 0, 0xb0, 1, 80, 0, 0xc0, 1, 0, 0x90, 67, 127, 0, 0xff, 0x51, 3, 0x03,
            0xd0, 0x90, 1, 0xb0, 66, 127, 0, 0xb0, 64, 0, 1, 0xb0, 123, 0, 1, 0xb0, 66, 0, 2, 0xf0,
            3, 0x7f, 0x7f, 4, 1, 0xf7, 4, 1, 0x7f, 0x7f, 0xf7, 2, 0xff, 0x2f, 0,
        ],
        48000,
    )
}

#[test]
fn seeking_preserves_exact_state_and_future_samples_at_file_event_boundaries() {
    let file = file();
    let targets: BTreeSet<_> = file
        .events()
        .flat_map(|event| {
            [
                event.sample.saturating_sub(1),
                event.sample,
                event.sample + 1,
            ]
        })
        .filter(|frame| *frame <= file.duration_frames())
        .collect();
    let base = MidiArticulation {
        amplitude: MidiEnvelope {
            attack_seconds: 0.0037,
            decay_seconds: 0.0113,
            sustain: 0.83,
            release_seconds: 0.0071,
            ..Default::default()
        },
        pitch: MidiEnvelope {
            attack_seconds: 0.0027,
            decay_seconds: 0.0171,
            sustain: 0.37,
            release_seconds: 0.0137,
            ..Default::default()
        },
        lfo_delay_seconds: 0.003,
        lfo_gain_db: -3.0,
        mod_wheel_gain_db: -7.0,
        ..Default::default()
    };
    for (articulation, looped) in [
        (base, true),
        (
            MidiArticulation {
                pitch_envelope_cents: 317.31,
                ..base
            },
            true,
        ),
        (
            MidiArticulation {
                lfo_pitch_cents: 37.0,
                mod_wheel_pitch_cents: 129.0,
                ..base
            },
            true,
        ),
        (
            MidiArticulation {
                mod_wheel_pitch_cents: 129.0,
                ..base
            },
            true,
        ),
        (base, false),
    ] {
        let bank = source(articulation, looped);
        for looping in [false, true] {
            for playback_rate in [0.37, 1.13, 2.0] {
                for &frame in &targets {
                    let options = MidiSamplerOptions {
                        max_voices: 2,
                        looping,
                        ..Default::default()
                    };
                    let mut sequential = Sampler::new(
                        &acacia_audio_core::AudioMemory::default(),
                        bank.clone(),
                        Some(file.clone()),
                        48000,
                        options,
                    )
                    .unwrap();
                    let mut sought = Sampler::new(
                        &acacia_audio_core::AudioMemory::default(),
                        bank.clone(),
                        Some(file.clone()),
                        48000,
                        options,
                    )
                    .unwrap();
                    for sample in 0..frame {
                        sequential.sample(sample, playback_rate);
                    }
                    sought.seek_file(frame, playback_rate).unwrap();
                    let actual =
                        serde_json::to_value(BorrowedMidiSampler::capture(&sought)).unwrap();
                    let expected =
                        serde_json::to_value(BorrowedMidiSampler::capture(&sequential)).unwrap();
                    assert_eq!(
                        actual, expected,
                        "frame={frame} playback_rate={playback_rate} looping={looping} looped={looped} art={articulation:?}"
                    );
                    for sample in frame..frame + 256 {
                        assert_eq!(
                            sought.sample(sample, playback_rate).map(f32::to_bits),
                            sequential.sample(sample, playback_rate).map(f32::to_bits),
                            "seek={frame} sample={sample} playback_rate={playback_rate} art={articulation:?}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn advancing_zero_frames_does_not_retire_a_just_released_note() {
    let mut sampler = sampler(MidiArticulation::default());
    sampler.message(&[0x90, 60, 127, 0x80, 60, 0]);
    let before = serde_json::to_value(BorrowedMidiSampler::capture(&sampler)).unwrap();
    sampler.engine.advance(0, 1.0);
    assert_eq!(
        serde_json::to_value(BorrowedMidiSampler::capture(&sampler)).unwrap(),
        before
    );
    sampler.engine.advance(1, 1.0);
    assert!(sampler.engine.slots.iter().all(|slot| slot.note.is_none()));
}
