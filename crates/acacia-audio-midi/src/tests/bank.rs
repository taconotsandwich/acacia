use super::*;
use acacia_audio_core::engine::AudioClipInternal;

#[cfg(feature = "wav")]
#[path = "dls.rs"]
mod dls;

#[path = "bank_memory.rs"]
mod memory;

fn clip() -> AudioClip {
    AudioClip::buffered(Arc::from(vec![0.25; 64]), 48_000, 1, 64, 64.0 / 48_000.0)
}

fn region() -> MidiRegion {
    MidiRegion {
        keys: MidiKeyRange::default(),
        velocities: MidiKeyRange::default(),
        sample: 0,
        sample_options: MidiSampleOptions::default(),
        key_group: 0,
        self_non_exclusive: false,
        articulation: None,
    }
}

fn instrument() -> MidiInstrument {
    MidiInstrument {
        bank: 0,
        program: 0,
        drums: false,
        name: "test instrument".into(),
        regions: vec![region()],
        articulation: MidiArticulation::default(),
    }
}

#[test]
fn bank_preserves_layers_and_finds_distinct_bank_program_and_drum_locales() {
    let mut melodic = instrument();
    melodic.bank = 129;
    melodic.program = 7;
    melodic.regions.push(MidiRegion {
        keys: MidiKeyRange { low: 48, high: 72 },
        velocities: MidiKeyRange { low: 64, high: 127 },
        sample_options: MidiSampleOptions {
            root_key: 64,
            fine_tune_cents: -13.0,
            loop_region: Some(MidiSampleLoop {
                start_frame: 8,
                length_frames: 56,
            }),
            ..Default::default()
        },
        ..region()
    });
    let mut drums = melodic.clone();
    drums.drums = true;
    drums.regions[0].key_group = 1;
    let bank = MidiSampleBank::new(
        &acacia_audio_core::AudioMemory::default(),
        vec![clip()],
        vec![drums, melodic, instrument()],
        MidiBankOptions::default(),
    )
    .unwrap();
    let melodic = bank.find_instrument(129, 7, false).unwrap();
    assert_eq!(melodic.regions.len(), 2);
    assert!(melodic.regions[1].keys.contains(60));
    assert!(!melodic.regions[1].velocities.contains(63));
    assert!(melodic.regions[1].velocities.contains(127));
    assert_eq!(bank.find_instrument(129, 7, true).unwrap().regions[0].key_group, 1);
    assert!(bank.find_instrument(129, 0, false).is_none());
    assert_eq!(bank.info().sample_count, 1);
    assert_eq!(bank.info().instrument_count, 3);
    assert_eq!(bank.get_sample(0).unwrap().frames, 64);
    assert_eq!(
        bank.get_sample(1).unwrap_err().to_string(),
        invalid("sample index is outside the bank").to_string()
    );
    let order = [0, 1, 2].map(|index| {
        let instrument = bank.get_instrument(index).unwrap();
        (instrument.drums, instrument.bank)
    });
    assert_eq!(order, [(false, 0), (false, 129), (true, 129)]);
    assert_eq!(
        bank.get_instrument(3).unwrap_err().to_string(),
        invalid("instrument index is outside the bank").to_string()
    );
    assert_eq!(bank.instruments()[0].bank, 0);
    assert_eq!(bank.samples()[0].frames, 64);
}

#[test]
fn shared_sample_allocations_are_budgeted_once_and_clones_keep_the_bank_alive() {
    let sample = clip();
    let second = sample.clone();
    let options = MidiBankOptions {
        max_decoded_bytes: 256,
        ..Default::default()
    };
    let bank = MidiSampleBank::new(
        &acacia_audio_core::AudioMemory::default(),
        vec![sample, second],
        vec![instrument()],
        options,
    )
    .unwrap();
    assert_eq!(bank.info().decoded_bytes, 256);
    let clone = bank.clone();
    drop(bank);
    assert_eq!(clone.samples()[1].sample_bytes(), 256);
    assert!(
        MidiSampleBank::new(
            &acacia_audio_core::AudioMemory::default(),
            vec![clip(), clip()],
            vec![instrument()],
            options
        )
        .is_err()
    );
}

#[test]
fn bad_pcm_references_ranges_loops_and_duplicate_locales_fail_before_use() {
    let valid = clip();
    for bad in [
        {
            let mut changed = valid.clone();
            changed.channels = 0;
            changed
        },
        {
            let mut changed = valid.clone();
            changed.frames = 65;
            changed
        },
        {
            let mut changed = valid.clone();
            changed.frames = (1u64 << 32) + 64;
            changed
        },
        {
            let mut changed = valid.clone();
            changed.sample_rate = 0;
            changed
        },
        {
            let mut changed = valid.clone();
            *acacia_audio_core::engine::clip_data_mut(&mut changed) = AudioClipData::Buffer(Arc::from([f32::NAN; 64]));
            changed
        },
        {
            let mut changed = valid.clone();
            changed.load_type = acacia_audio_core::AudioClipLoadType::Streaming;
            changed
        },
    ] {
        assert!(
            MidiSampleBank::new(
                &acacia_audio_core::AudioMemory::default(),
                vec![bad],
                vec![instrument()],
                MidiBankOptions::default()
            )
            .is_err()
        );
    }
    let bad_regions = [
        MidiRegion { sample: 1, ..region() },
        MidiRegion {
            keys: MidiKeyRange { low: 70, high: 60 },
            ..region()
        },
        MidiRegion {
            velocities: MidiKeyRange { low: 0, high: 128 },
            ..region()
        },
        MidiRegion {
            sample_options: MidiSampleOptions {
                loop_region: Some(MidiSampleLoop {
                    start_frame: 64,
                    length_frames: 1,
                }),
                ..Default::default()
            },
            ..region()
        },
        MidiRegion {
            sample_options: MidiSampleOptions {
                loop_region: Some(MidiSampleLoop {
                    start_frame: u64::MAX,
                    length_frames: 2,
                }),
                ..Default::default()
            },
            ..region()
        },
        MidiRegion {
            sample_options: MidiSampleOptions {
                loop_region: Some(MidiSampleLoop {
                    start_frame: 0,
                    length_frames: 0,
                }),
                ..Default::default()
            },
            ..region()
        },
        MidiRegion {
            sample_options: MidiSampleOptions {
                fine_tune_cents: f32::INFINITY,
                ..Default::default()
            },
            ..region()
        },
    ];
    for bad in bad_regions {
        let mut instrument = instrument();
        instrument.regions = vec![bad];
        assert!(
            MidiSampleBank::new(
                &acacia_audio_core::AudioMemory::default(),
                vec![valid.clone()],
                vec![instrument],
                MidiBankOptions::default()
            )
            .is_err()
        );
    }
    assert!(
        MidiSampleBank::new(
            &acacia_audio_core::AudioMemory::default(),
            vec![valid],
            vec![instrument(), instrument()],
            MidiBankOptions::default()
        )
        .is_err()
    );
}

#[test]
fn region_articulation_and_bank_budgets_are_validated() {
    let mut instrument = instrument();
    instrument.regions[0].articulation = Some(MidiArticulation {
        amplitude: MidiEnvelope {
            sustain: f32::NAN,
            ..Default::default()
        },
        ..Default::default()
    });
    assert!(
        MidiSampleBank::new(
            &acacia_audio_core::AudioMemory::default(),
            vec![clip()],
            vec![instrument.clone()],
            MidiBankOptions::default()
        )
        .is_err()
    );
    instrument.regions[0].articulation = Some(MidiArticulation {
        amplitude: MidiEnvelope {
            attack_seconds: 0.05,
            decay_seconds: 1.0,
            sustain: 0.8,
            release_seconds: 0.1,
            ..Default::default()
        },
        lfo_pitch_cents: 30.0,
        mod_wheel_pitch_cents: 100.0,
        ..Default::default()
    });
    instrument.regions.push(region());
    for options in [
        MidiBankOptions {
            max_regions: 1,
            ..Default::default()
        },
        MidiBankOptions {
            max_decoded_bytes: 255,
            ..Default::default()
        },
        MidiBankOptions {
            max_samples: 0,
            ..Default::default()
        },
        MidiBankOptions {
            max_file_bytes: u32::MAX,
            ..Default::default()
        },
    ] {
        assert!(
            MidiSampleBank::new(
                &acacia_audio_core::AudioMemory::default(),
                vec![clip()],
                vec![instrument.clone()],
                options
            )
            .is_err()
        );
    }
    let bank = MidiSampleBank::new(
        &acacia_audio_core::AudioMemory::default(),
        vec![clip()],
        vec![instrument],
        MidiBankOptions::default(),
    )
    .unwrap();
    assert_eq!(
        bank.instruments()[0].regions[0].articulation.unwrap().amplitude.sustain,
        0.8
    );
}

#[test]
fn a_recording_over_the_decoded_budget_is_refused_before_its_pcm_is_admitted() {
    let memory = acacia_audio_core::AudioMemory::default();
    memory.set_limit(None, 1 << 20).unwrap();
    // One f32 past 512 MiB; the zeroed pages stay untouched, so they cost no resident memory.
    let saved = recording::RecordedBank {
        samples: vec![recording::RecordedSample {
            sample_rate: 48_000,
            channels: 1,
            shared: None,
            samples: vec![0.0; 134_217_729],
        }],
        instruments: Vec::new(),
    };
    assert!(matches!(
        saved.prepare(&memory),
        Err(AudioError::InvalidParameter {
            reason: "decoded sample-bank memory budget exceeded",
            ..
        })
    ));
}
