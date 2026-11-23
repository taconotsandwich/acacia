use super::*;
use acacia_audio_core::AudioClip;
#[cfg(test)]
use acacia_audio_mixer::midi::bank::MidiSampleBank;
#[cfg(test)]
use acacia_audio_mixer::midi::file::MidiFileTimeline;
use acacia_audio_mixer::sampler::SamplerInternal;
use acacia_audio_mixer::{
    midi::bank::MidiArticulation, midi::bank::MidiBankOptions, midi::bank::MidiEnvelope,
    midi::bank::MidiInstrument, midi::bank::MidiKeyRange, midi::bank::MidiRegion,
    midi::bank::MidiSampleLoop, midi::bank::MidiSampleOptions, midi::file::MidiFile,
    midi::file::MidiFileOptions,
};
use acacia_audio_mixer::{midi::sampler::MidiSamplerOptions, midi::sampler::Sampler};

#[path = "sampler_acceptance.rs"]
mod acceptance;
#[path = "sampler_controls.rs"]
mod controls;
#[path = "sampler_memory.rs"]
mod memory;
#[path = "sampler_packet_memory.rs"]
mod packet_memory;
#[path = "sampler_recording.rs"]
mod recording;
#[path = "sampler_render.rs"]
mod render;
#[path = "sampler_seek.rs"]
mod seek;
#[path = "sampler_voice.rs"]
mod voice;

fn region() -> MidiRegion {
    MidiRegion {
        keys: MidiKeyRange::default(),
        velocities: MidiKeyRange::default(),
        sample: 0,
        sample_options: MidiSampleOptions {
            loop_region: Some(MidiSampleLoop {
                start_frame: 0,
                length_frames: 1,
            }),
            ..Default::default()
        },
        key_group: 0,
        self_non_exclusive: false,
        articulation: None,
    }
}

fn bank(regions: Vec<MidiRegion>, art: MidiArticulation) -> MidiSampleBank {
    MidiSampleBank::new(
        &acacia_audio_core::AudioMemory::default(),
        vec![AudioClip::buffered(vec![1.0].into(), 100, 1, 1, 0.01)],
        vec![MidiInstrument {
            bank: 0,
            program: 0,
            drums: false,
            name: "tone".into(),
            regions,
            articulation: art,
        }],
        MidiBankOptions::default(),
    )
    .unwrap()
}

fn sampler(art: MidiArticulation) -> Box<Sampler> {
    let mut value = Sampler::new(
        &acacia_audio_core::AudioMemory::default(),
        bank(vec![region()], art),
        None,
        100,
        MidiSamplerOptions {
            max_voices: 8,
            device_id: 0,
            ..Default::default()
        },
    )
    .unwrap();
    value.message(&[0xb0, 7, 127]);
    value.message(&[0xb0, 10, 0]);
    value
}

fn timeline(track: &[u8], rate: u32) -> MidiFileTimeline {
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\0\x32MTrk".to_vec();
    bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
    bytes.extend_from_slice(track);
    MidiFile::parse(
        &acacia_audio_core::AudioMemory::default(),
        &bytes,
        MidiFileOptions::default(),
    )
    .unwrap()
    .timeline(0, rate)
    .unwrap()
}

fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 2e-5, "{actual} != {expected}");
}

#[test]
fn envelope_attack_is_linear_decay_and_release_are_decibels() {
    let mut value = sampler(MidiArticulation {
        amplitude: MidiEnvelope {
            attack_seconds: 0.1,
            decay_seconds: 0.2,
            sustain: 0.5,
            release_seconds: 0.2,
            ..Default::default()
        },
        ..Default::default()
    });
    value.message(&[0x90, 60, 127]);
    for frame in 0..=10 {
        close(value.sample(0, 1.0)[0], frame as f32 / 10.0);
    }
    for frame in 1..=10 {
        close(
            value.sample(0, 1.0)[0],
            10.0_f32.powf(-4.8 * frame as f32 / 20.0),
        );
    }
    close(value.sample(0, 1.0)[0], 10.0_f32.powf(-2.4));
    value.message(&[0x80, 60, 0]);
    for frame in 0..10 {
        close(
            value.sample(0, 1.0)[0],
            10.0_f32.powf(-2.4 - 4.8 * frame as f32 / 20.0),
        );
    }
    close(value.sample(0, 1.0)[0], 0.0);
    assert_eq!(value.engine.active(), 0);
}

#[test]
fn immediate_attack_preserves_first_transient_and_keyoff_releases_during_attack() {
    let mut value = sampler(MidiArticulation {
        amplitude: MidiEnvelope {
            sustain: 0.5,
            ..Default::default()
        },
        ..Default::default()
    });
    value.message(&[0x90, 60, 127]);
    close(value.sample(0, 1.0)[0], 1.0);
    close(value.sample(0, 1.0)[0], 10.0_f32.powf(-2.4));
    value.key_off();
    assert_eq!(value.sample(0, 1.0), [0.0; 2]);
    assert!(value.finished());
    value.message(&[0x90, 60, 127]);
    assert_eq!(value.sample(0, 1.0), [0.0; 2]);

    let mut value = sampler(MidiArticulation {
        amplitude: MidiEnvelope {
            attack_seconds: 1.0,
            release_seconds: 1.0,
            ..Default::default()
        },
        ..Default::default()
    });
    value.message(&[0x90, 60, 127]);
    for _ in 0..50 {
        value.sample(0, 1.0);
    }
    value.message(&[0x80, 60, 0]);
    close(value.sample(0, 1.0)[0], 0.5);
    close(value.sample(0, 1.0)[0], 0.5 * 10.0_f32.powf(-4.8 / 100.0));
}

#[test]
fn velocity_and_key_scale_envelope_times_in_time_cents() {
    use acacia_audio_mixer::midi::sampler::envelope::{Envelope, EnvelopeKind};
    let mut env = Envelope::new(
        MidiEnvelope {
            attack_seconds: 1.0,
            velocity_attack_cents: -2400.0,
            decay_seconds: 1.0,
            key_decay_cents: 2400.0,
            sustain: 0.0,
            ..Default::default()
        },
        EnvelopeKind::Pitch,
        64,
        64,
        100,
    );
    for _ in 0..25 {
        env.advance();
    }
    close(env.value(), 0.5);
    for _ in 0..25 {
        env.advance();
    }
    close(env.value(), 1.0);
    for _ in 0..100 {
        env.advance();
    }
    close(env.value(), 0.5);
}

#[test]
fn volume_expression_velocity_pan_and_signed_lfo_gain_match_signal_levels() {
    let mut value = sampler(MidiArticulation::default());
    value.message(&[0xb0, 7, 64, 0xb0, 11, 64, 0x90, 60, 64]);
    close(value.sample(0, 1.0)[0], (64.0_f32 / 127.0).powi(6));
    value.message(&[0xb0, 7, 127, 0xb0, 11, 127, 0xb0, 10, 127]);
    let output = value.sample(0, 1.0);
    close(output[0], 0.0);
    close(output[1], (64.0_f32 / 127.0).powi(2));
    value.message(&[0xb0, 10, 64]);
    let output = value.sample(0, 1.0);
    close(
        output[0].powi(2) + output[1].powi(2),
        (64.0_f32 / 127.0).powi(4),
    );

    let mut value = sampler(MidiArticulation {
        lfo_hz: 25.0,
        lfo_delay_seconds: 0.0,
        lfo_gain_db: -6.0,
        ..Default::default()
    });
    value.message(&[0x90, 60, 127]);
    close(value.sample(0, 1.0)[0], 1.0);
    close(value.sample(0, 1.0)[0], 10.0_f32.powf(-3.0 / 20.0));
    close(value.sample(0, 1.0)[0], 10.0_f32.powf(-6.0 / 20.0));
}

#[test]
fn midi_file_notes_and_escaped_packets_render_on_exact_frames_and_loop_without_stuck_notes() {
    let file = timeline(
        &[
            0, 0xb0, 7, 127, 0, 0xb0, 10, 0, 10, 0x90, 60, 127, 10, 0x80, 60, 0, 10, 0xff, 0x2f, 0,
        ],
        100,
    );
    let mut value = Sampler::new(
        &acacia_audio_core::AudioMemory::default(),
        bank(vec![region()], MidiArticulation::default()),
        Some(file),
        100,
        MidiSamplerOptions {
            max_voices: 4,
            device_id: 0,
            ..Default::default()
        },
    )
    .unwrap();
    value.set_looping(true).unwrap();
    for frame in 0..60 {
        close(
            value.sample(0, 1.0)[0],
            if (10..20).contains(&(frame % 30)) {
                1.0
            } else {
                0.0
            },
        );
    }
    value.set_looping(false).unwrap();
    for _ in 0..31 {
        value.sample(0, 1.0);
    }
    assert!(value.finished());

    let escaped = timeline(
        &[
            0, 0xf7, 6, 0xb0, 7, 127, 0xb0, 10, 0, 10, 0xf7, 3, 0x90, 60, 127, 10, 0xf7, 3, 0x80,
            60, 0, 10, 0xff, 0x2f, 0,
        ],
        100,
    );
    let mut value = Sampler::new(
        &acacia_audio_core::AudioMemory::default(),
        bank(vec![region()], MidiArticulation::default()),
        Some(escaped),
        100,
        MidiSamplerOptions {
            max_voices: 4,
            device_id: 0,
            ..Default::default()
        },
    )
    .unwrap();
    for frame in 0..31 {
        close(
            value.sample(0, 1.0)[0],
            if (10..20).contains(&frame) { 1.0 } else { 0.0 },
        );
    }
    assert!(value.finished());
}
