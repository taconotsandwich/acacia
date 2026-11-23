use super::*;
use acacia_audio_core::resample::{BufferedLoop, ResampleScratch, buffered_frame};
use acacia_audio_mixer::midi::bank::MidiArticulation;
use acacia_audio_mixer::midi::bank::MidiBankOptions;
use acacia_audio_mixer::midi::bank::MidiEnvelope;
#[cfg(test)]
use acacia_audio_mixer::midi::bank::MidiSampleBank;
use acacia_audio_mixer::midi::bank::MidiSampleLoop;
use acacia_audio_mixer::sampler::SamplerInternal;

#[test]
fn disabled_key_tracking_removes_key_pitch_but_still_subtracts_sample_unity_note() {
    let mut value = sampler(MidiArticulation {
        key_tracking: false,
        ..Default::default()
    });
    value.message(&[0x90, 36, 127, 0x90, 84, 127]);
    value.sample(0, 1.0);
    for note in value
        .engine
        .slots
        .iter()
        .filter_map(|slot| slot.note.as_ref())
    {
        assert!((note.position - 1.0 / 32.0).abs() < 1e-12);
    }
}

#[test]
fn valid_extreme_pitch_settings_remain_finite_at_large_resampling_ratios() {
    let art = MidiArticulation {
        pitch_envelope_cents: 32768.0,
        lfo_pitch_cents: 32768.0,
        mod_wheel_pitch_cents: 32768.0,
        lfo_hz: 0.25,
        lfo_delay_seconds: 0.0,
        ..Default::default()
    };
    let mut region = region();
    region.sample_options.root_key = 0;
    region.sample_options.fine_tune_cents = 32767.0;
    let bank = MidiSampleBank::new(
        &acacia_audio_core::AudioMemory::default(),
        vec![AudioClip::buffered(
            vec![1.0].into(),
            u32::MAX,
            1,
            1,
            1.0 / f64::from(u32::MAX),
        )],
        bank(vec![region], art).instruments().to_vec(),
        Default::default(),
    )
    .unwrap();
    let mut value = Sampler::new(
        &acacia_audio_core::AudioMemory::default(),
        bank,
        None,
        1,
        MidiSamplerOptions {
            max_voices: 1,
            ..Default::default()
        },
    )
    .unwrap();
    value.message(&[0xb0, 1, 127, 0x90, 127, 127]);
    for frame in 0..4 {
        let output = value.sample(frame, 4.0);
        assert!(
            output.iter().all(|sample| sample.is_finite()),
            "frame {frame}: {output:?}"
        );
    }
}

#[test]
fn file_chase_matches_continuous_envelopes_tuning_pedals_and_sample_positions() {
    let art = MidiArticulation {
        amplitude: MidiEnvelope {
            attack_seconds: 0.1,
            release_seconds: 0.2,
            ..Default::default()
        },
        lfo_pitch_cents: 80.0,
        lfo_hz: 7.0,
        ..Default::default()
    };
    let file = timeline(
        &[
            0, 0xb0, 7, 127, 0, 0x90, 60, 127, 5, 0xb0, 64, 127, 3, 0x80, 60, 0, 2, 0xe0, 127, 127,
            5, 0xb0, 64, 0, 20, 0xff, 0x2f, 0,
        ],
        100,
    );
    let bank = bank(vec![region()], art);
    for frame in [0, 4, 9, 14, 20, 35] {
        let options = MidiSamplerOptions {
            max_voices: 2,
            ..Default::default()
        };
        let mut original = Sampler::new(
            &acacia_audio_core::AudioMemory::default(),
            bank.clone(),
            Some(file.clone()),
            100,
            options,
        )
        .unwrap();
        let mut sought = Sampler::new(
            &acacia_audio_core::AudioMemory::default(),
            bank.clone(),
            Some(file.clone()),
            100,
            options,
        )
        .unwrap();
        for sample in 0..frame {
            original.sample(sample, 1.5);
        }
        sought.seek_file(frame, 1.5).unwrap();
        for sample in frame..frame + 20 {
            let a = original.sample(sample, 1.5);
            let b = sought.sample(sample, 1.5);
            close(a[0], b[0]);
            close(a[1], b[1]);
        }
    }
}

#[test]
fn loop_filter_matches_periodic_pcm_at_seams_and_retains_the_first_attack() {
    let data: Vec<_> = (0..1024)
        .map(|frame| (frame as f32 * 0.071).sin())
        .collect();
    let periodic: Vec<_> = (0..2048).map(|frame| data[256 + frame % 128]).collect();
    for ratio in [0.75, 1.25, 3.9, 7.9] {
        let mut actual_scratch =
            ResampleScratch::new(&acacia_audio_core::AudioMemory::default()).unwrap();
        let mut expected_scratch =
            ResampleScratch::new(&acacia_audio_core::AudioMemory::default()).unwrap();
        for frame in [0, 1, 63, 126, 127] {
            let phase = frame as f64 + 0.37;
            let actual = buffered_frame(
                &data,
                1,
                256.0 + phase,
                ratio,
                Some(BufferedLoop {
                    start: 256,
                    end: 384,
                    wrapped: true,
                }),
                &mut actual_scratch,
            );
            let expected = buffered_frame(
                &periodic,
                1,
                512.0 + phase,
                ratio,
                None,
                &mut expected_scratch,
            );
            close(actual[0], expected[0]);
        }
        let actual = buffered_frame(
            &data,
            1,
            128.37,
            ratio,
            Some(BufferedLoop {
                start: 256,
                end: 384,
                wrapped: false,
            }),
            &mut actual_scratch,
        );
        let expected = buffered_frame(&data, 1, 128.37, ratio, None, &mut expected_scratch);
        close(actual[0], expected[0]);
    }
}

#[test]
fn note_pitch_and_loop_cursor_advance_at_source_rate_with_live_bend() {
    let mut region = region();
    region.sample_options.loop_region = Some(MidiSampleLoop {
        start_frame: 2,
        length_frames: 6,
    });
    let base = bank(vec![super::region()], MidiArticulation::default());
    let mut instruments = base.instruments().to_vec();
    instruments[0].regions = vec![region];
    let bank = MidiSampleBank::new(
        &acacia_audio_core::AudioMemory::default(),
        vec![AudioClip::buffered(vec![1.0; 8].into(), 100, 1, 8, 0.08)],
        instruments,
        MidiBankOptions::default(),
    )
    .unwrap();
    let mut value = Sampler::new(
        &acacia_audio_core::AudioMemory::default(),
        bank,
        None,
        100,
        MidiSamplerOptions {
            max_voices: 4,
            device_id: 0,
            ..Default::default()
        },
    )
    .unwrap();
    value.message(&[0x90, 72, 127]);
    for _ in 0..3 {
        value.sample(0, 1.0);
    }
    assert_eq!(value.engine.slots[0].note.as_ref().unwrap().position, 6.0);
    value.sample(0, 1.0);
    let note = value.engine.slots[0].note.as_ref().unwrap();
    assert_eq!(note.position, 2.0);
    assert!(note.wrapped);
    value.message(&[0xb0, 101, 0, 0xb0, 100, 0, 0xb0, 6, 12, 0xe0, 0, 0]);
    value.sample(0, 1.0);
    assert_eq!(value.engine.slots[0].note.as_ref().unwrap().position, 3.0);
}

#[test]
fn prepared_midi_decoding_voice_allocation_filtering_and_retirement_never_allocate() {
    use acacia_benchmark_support::counting_alloc::measure_memory_operations;
    let mut value = sampler(MidiArticulation {
        amplitude: MidiEnvelope {
            release_seconds: 0.01,
            ..Default::default()
        },
        ..Default::default()
    });
    let operations = measure_memory_operations(|| {
        for key in 60..76 {
            value.message(&[0x90, key, 100, 0xb0, 1, 127, 0xe0, 0, 70]);
            for _ in 0..16 {
                value.sample(0, 1.0);
            }
        }
        value.message(&[0xb0, 64, 127, 0xb0, 123, 0, 0xb0, 64, 0]);
        for _ in 0..8 {
            value.sample(0, 1.0);
        }
        value.message(&[0xff]);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(value.engine.active(), 0);
}
