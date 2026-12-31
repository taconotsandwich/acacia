use crate::{
    MidiArticulation, MidiBankOptions, MidiEnvelope, MidiKeyRange, MidiSampleBank, MidiSampleLoop, MidiSampleOptions,
};
use acacia_audio_core::{AudioClipData, AudioError};
use proptest::prelude::*;

use acacia_benchmark_support::midi_dls_fixture as fixtures;
use fixtures::*;

fn load(bytes: &[u8]) -> MidiSampleBank {
    MidiSampleBank::from_dls(
        &acacia_audio_core::AudioMemory::default(),
        bytes,
        MidiBankOptions::default(),
    )
    .unwrap()
}

fn patch_u32(bytes: &mut [u8], chunk: &[u8; 4], field: usize, value: u32) {
    let offset = bytes.windows(4).position(|candidate| candidate == chunk).unwrap()
        + if chunk == b"RIFF" { 4 } else { 8 }
        + field;
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

#[test]
fn pool_offsets_order_padding_aliases_and_region_overrides_resolve_correctly() {
    let first = wave(8, &[0, 128, 255, 64], &[]);
    let second = wave(
        16,
        &[0, 64, 0, 192, 255, 127, 0, 128],
        &sample_options(64, -13, -6, Some((1, 3))),
    );
    let prefix = chunk(b"JUNK", &[1, 2, 3]);
    let cues = [
        (prefix.len() + first.len()) as u32,
        prefix.len() as u32,
        prefix.len() as u32,
    ];
    let pool = [prefix, first, second].concat();
    let local_art = articulation(&[(0, 0, 4, 0, 250 * 65_536)]);
    let regions = [
        region(0, &[], &[]),
        region(1, &sample_options(70, 5, -12, Some((0, 2))), &local_art),
        region(2, &[], &[]),
    ];
    let bytes = collection(&regions, &[], &cues, &pool);
    let bank = load(&bytes);
    assert_eq!((bank.samples().len(), bank.info().decoded_bytes), (2, 32));
    let instrument = bank.find_instrument(130, 7, true).unwrap();
    assert_eq!(instrument.name, "test instrument");
    assert_eq!(
        instrument.regions.iter().map(|r| r.sample).collect::<Vec<_>>(),
        [1, 0, 0]
    );
    assert_eq!(
        instrument.regions[0].sample_options,
        MidiSampleOptions {
            root_key: 64,
            fine_tune_cents: -13.0,
            gain_db: -6.0,
            loop_region: Some(MidiSampleLoop {
                start_frame: 1,
                length_frames: 3
            }),
        }
    );
    assert_eq!(instrument.regions[1].sample_options.root_key, 70);
    assert_eq!(
        instrument.regions[1].sample_options.loop_region.unwrap().length_frames,
        2
    );
    assert_eq!(instrument.regions[1].articulation.unwrap().pan, 0.5);
    assert_eq!(instrument.regions[2].sample_options, MidiSampleOptions::default());
    assert_eq!(instrument.regions[0].key_group, 5);
    assert!(instrument.regions[0].self_non_exclusive);
    assert_eq!(instrument.regions[0].velocities, MidiKeyRange { low: 64, high: 127 });
    let AudioClipData::Buffer(pcm) = acacia_audio_core::engine::clip_data(&bank.samples()[0]) else {
        panic!("resident PCM");
    };
    assert_eq!(&**pcm, &[-1.0, 0.0, 127.0 / 128.0, -0.5]);
    let AudioClipData::Buffer(pcm) = acacia_audio_core::engine::clip_data(&bank.samples()[1]) else {
        panic!("resident PCM");
    };
    assert_eq!(&**pcm, &[0.5, -0.5, 32767.0 / 32768.0, -1.0]);
}

#[test]
fn articulation_converts_fixed_point_units_and_every_level_one_control() {
    let fixed = |units: i32| units * 65_536;
    let frequency = ((6900.0f64 + 1200.0 * (5.0f64 / 440.0).log2()) * 65_536.0).round() as i32;
    let art = articulation(&[
        (0, 0, 0x104, 0, frequency),
        (0, 0, 0x105, 0, fixed(-1200)),
        (1, 0, 1, 0, fixed(-30)),
        (1, 0, 3, 0, fixed(100)),
        (1, 0x81, 1, 0, fixed(-60)),
        (1, 0x81, 3, 0, fixed(200)),
        (0, 0, 0x206, 0, fixed(-1200)),
        (0, 0, 0x207, 0, fixed(1200)),
        (0, 0, 0x209, 0, i32::MIN),
        (0, 0, 0x20a, 0, fixed(750)),
        (2, 0, 0x206, 0, fixed(-2400)),
        (3, 0, 0x207, 0, fixed(1200)),
        (0, 0, 0x30a, 0, 0),
        (0, 0, 0x30b, 0, fixed(2400)),
        (0, 0, 0x30d, 0, fixed(-2400)),
        (0, 0, 0x30e, 0, fixed(500)),
        (2, 0, 0x30a, 0, fixed(1200)),
        (3, 0, 0x30b, 0, fixed(-1200)),
        (5, 0, 3, 0, fixed(1200)),
        (0, 0, 4, 0, fixed(-250)),
        (3, 0, 3, 0, 0),
        (0x7000, 0, 0x7001, 0, 123),
    ]);
    let bank = load(&collection(
        &[region(0, &[], &[])],
        &art,
        &[0],
        &wave(8, &[128; 4], &[]),
    ));
    let art = bank.instruments()[0].articulation;
    assert!((art.lfo_hz - 5.0).abs() < 0.00001);
    assert_eq!(
        (art.lfo_delay_seconds, art.lfo_gain_db, art.lfo_pitch_cents),
        (0.5, -3.0, 100.0)
    );
    assert_eq!((art.mod_wheel_gain_db, art.mod_wheel_pitch_cents), (-6.0, 200.0));
    assert_eq!(
        art.amplitude,
        MidiEnvelope {
            attack_seconds: 0.5,
            decay_seconds: 2.0,
            sustain: 0.75,
            release_seconds: 0.0,
            velocity_attack_cents: -2400.0,
            key_decay_cents: 1200.0
        }
    );
    assert_eq!(
        art.pitch,
        MidiEnvelope {
            attack_seconds: 1.0,
            decay_seconds: 4.0,
            sustain: 0.5,
            release_seconds: 0.25,
            velocity_attack_cents: 1200.0,
            key_decay_cents: -1200.0
        }
    );
    assert_eq!(
        (art.pitch_envelope_cents, art.pan, art.key_tracking),
        (1200.0, -0.5, false)
    );
}

#[test]
fn hybrid_banks_follow_the_level_one_regions_and_articulation() {
    let art = [
        articulation(&[(0, 0, 4, 0, 250 * 65_536)]),
        list(b"lar2", &chunk(b"art2", &[0xa5; 8])),
    ]
    .concat();
    let regions = [region(0, &[], &[]), list(b"rgn2", &[0xa5; 8])];
    let bank = load(&collection(&regions, &art, &[0], &wave(8, &[128; 4], &[])));
    assert_eq!(bank.instruments()[0].regions.len(), 1);
    assert_eq!(bank.instruments()[0].articulation.pan, 0.5);
    let only_level_two = collection(&[regions[1].clone()], &art, &[0], &wave(8, &[128; 4], &[]));
    assert!(matches!(
        MidiSampleBank::from_dls(
            &acacia_audio_core::AudioMemory::default(),
            &only_level_two,
            MidiBankOptions::default()
        ),
        Err(AudioError::UnsupportedFormat(_))
    ));
}

#[test]
fn truncations_bad_counts_and_invalid_pool_references_fail_cleanly() {
    let bytes = simple();
    for length in 0..bytes.len() {
        assert!(
            MidiSampleBank::from_dls(
                &acacia_audio_core::AudioMemory::default(),
                &bytes[..length],
                MidiBankOptions::default()
            )
            .is_err(),
            "length {length}"
        );
    }
    for (name, field, value) in [
        (b"RIFF", 0, u32::MAX),
        (b"colh", 0, 0),
        (b"colh", 0, 2),
        (b"insh", 0, 0),
        (b"insh", 0, 2),
        (b"insh", 4, 0x80),
        (b"insh", 8, 128),
        (b"ptbl", 0, 7),
        (b"ptbl", 4, u32::MAX),
        (b"ptbl", 12, 1),
        (b"wlnk", 8, 1),
        (b"wlnk", 4, 2),
    ] {
        let mut bad = bytes.clone();
        patch_u32(&mut bad, name, field, value);
        assert!(
            MidiSampleBank::from_dls(
                &acacia_audio_core::AudioMemory::default(),
                &bad,
                MidiBankOptions::default()
            )
            .is_err(),
            "{name:?} {field} {value}"
        );
    }
    let duplicate_format = wave(8, &[128; 4], &chunk(b"fmt ", &[0; 16]));
    let bad = collection(&[region(0, &[], &[])], &[], &[0], &duplicate_format);
    assert!(
        MidiSampleBank::from_dls(
            &acacia_audio_core::AudioMemory::default(),
            &bad,
            MidiBankOptions::default()
        )
        .is_err()
    );
}

#[test]
fn budgets_and_invalid_sample_or_articulation_records_are_rejected() {
    let bytes = simple();
    for options in [
        MidiBankOptions {
            max_file_bytes: bytes.len() as u32 - 1,
            ..Default::default()
        },
        MidiBankOptions {
            max_decoded_bytes: 15,
            ..Default::default()
        },
    ] {
        assert!(MidiSampleBank::from_dls(&acacia_audio_core::AudioMemory::default(), &bytes, options).is_err());
    }
    let options = MidiBankOptions {
        max_decoded_bytes: 16,
        ..Default::default()
    };
    assert_eq!(
        MidiSampleBank::from_dls(&acacia_audio_core::AudioMemory::default(), &bytes, options)
            .unwrap()
            .info()
            .decoded_bytes,
        16
    );
    for sample in [
        sample_options(128, 0, 0, None),
        sample_options(60, 0, 0, Some((1, 4))),
        sample_options(60, 0, 0, Some((0, 0))),
    ] {
        let bad = collection(&[region(0, &sample, &[])], &[], &[0], &wave(8, &[128; 4], &[]));
        assert!(
            MidiSampleBank::from_dls(
                &acacia_audio_core::AudioMemory::default(),
                &bad,
                MidiBankOptions::default()
            )
            .is_err()
        );
    }
    for connections in [
        vec![(0, 0, 0x206, 0, i32::MAX)],
        vec![(0, 0, 0x20a, 0, 1001 * 65_536)],
        vec![(0, 0, 4, 0, 0); 2],
        vec![(0, 0, 4, 0, 0); 257],
    ] {
        let bad = collection(
            &[region(0, &[], &[])],
            &articulation(&connections),
            &[0],
            &wave(8, &[128; 4], &[]),
        );
        assert!(
            MidiSampleBank::from_dls(
                &acacia_audio_core::AudioMemory::default(),
                &bad,
                MidiBankOptions::default()
            )
            .is_err()
        );
    }
}

fn named(name: &[u8]) -> Result<MidiSampleBank, AudioError> {
    let mut header = 1u32.to_le_bytes().to_vec();
    header.extend_from_slice(&0x8000_0102u32.to_le_bytes());
    header.extend_from_slice(&7u32.to_le_bytes());
    let instrument = list(
        b"ins ",
        &[
            list(b"INFO", &chunk(b"INAM", name)),
            list(b"lrgn", &region(0, &[], &[])),
            chunk(b"insh", &header),
        ]
        .concat(),
    );
    let mut table = 12u32.to_le_bytes().to_vec();
    table.extend_from_slice(&1u32.to_le_bytes());
    table.extend_from_slice(&[0xa5; 4]);
    table.extend_from_slice(&0u32.to_le_bytes());
    let data = [
        b"DLS ".to_vec(),
        list(b"wvpl", &wave(8, &[128; 4], &[])),
        list(b"lins", &instrument),
        chunk(b"ptbl", &table),
        chunk(b"colh", &1u32.to_le_bytes()),
    ]
    .concat();
    MidiSampleBank::from_dls(
        &acacia_audio_core::AudioMemory::default(),
        &chunk(b"RIFF", &data),
        MidiBankOptions::default(),
    )
}

#[test]
fn instrument_names_hold_up_to_4096_bytes_after_replacement_characters() {
    let longest = vec![b'a'; 4096];
    assert_eq!(named(&longest).unwrap().instruments()[0].name.as_bytes(), longest);
    let terminated = [longest.as_slice(), &[0, b'b']].concat();
    assert_eq!(named(&terminated).unwrap().instruments()[0].name.as_bytes(), longest);
    assert!(named(&vec![b'a'; 4098]).is_err());
    let replaced = [&[b'a'; 4094][..], &[0xff, b'a']].concat();
    assert!(named(&replaced).is_err());
}

#[test]
fn record_arrays_refuse_a_header_shorter_than_their_fixed_fields() {
    let articulated = |header: u32| {
        let mut data = header.to_le_bytes().to_vec();
        data.extend_from_slice(&0u32.to_le_bytes());
        collection(
            &[region(0, &[], &[])],
            &list(b"lart", &chunk(b"art1", &data)),
            &[0],
            &wave(8, &[128; 4], &[]),
        )
    };
    assert_eq!(
        load(&articulated(8)).instruments()[0].articulation,
        MidiArticulation::default()
    );
    assert!(
        MidiSampleBank::from_dls(
            &acacia_audio_core::AudioMemory::default(),
            &articulated(4),
            MidiBankOptions::default()
        )
        .is_err()
    );
}

#[test]
fn a_sixteen_byte_loop_record_is_complete() {
    // The loop record follows the chunk header and the 24-byte sample header.
    const LOOP_SIZE: usize = 8 + 24;
    let looped = |size: u32| {
        let mut options = sample_options(60, 0, 0, Some((1, 2)));
        options[LOOP_SIZE..LOOP_SIZE + 4].copy_from_slice(&size.to_le_bytes());
        collection(&[region(0, &[], &[])], &[], &[0], &wave(8, &[128; 4], &options))
    };
    assert_eq!(
        load(&looped(16)).instruments()[0].regions[0].sample_options.loop_region,
        Some(MidiSampleLoop {
            start_frame: 1,
            length_frames: 2
        })
    );
    assert!(
        MidiSampleBank::from_dls(
            &acacia_audio_core::AudioMemory::default(),
            &looped(15),
            MidiBankOptions::default()
        )
        .is_err()
    );
}

proptest! {
    #[test]
    fn malformed_nested_chunks_never_panic(data in proptest::collection::vec(any::<u8>(),0..2048)) {
        let bytes = chunk(b"RIFF",&[b"DLS ".as_slice(),&data].concat());
        let _ = MidiSampleBank::from_dls(&acacia_audio_core::AudioMemory::default(), &bytes,MidiBankOptions::default());
        let nested = collection(&[list(b"rgn ",&data)],&[],&[0],&wave(8,&[128;4],&[]));
        let _ = MidiSampleBank::from_dls(&acacia_audio_core::AudioMemory::default(), &nested,MidiBankOptions::default());
    }
}
#[test]
#[ignore = "requires ACACIA_MIDI_DLS_PATH pointing to an external DLS Level 1 bank"]
fn midi_dls_external_bank_import() {
    let path = std::env::var_os("ACACIA_MIDI_DLS_PATH").expect("external DLS bank path");
    let bytes = std::fs::read(path).expect("read external DLS bank");
    let bank = MidiSampleBank::from_dls(
        &acacia_audio_core::AudioMemory::default(),
        &bytes,
        MidiBankOptions::default(),
    )
    .expect("import external DLS bank");
    assert!(!bank.samples().is_empty());
    assert!(!bank.instruments().is_empty());
    eprintln!(
        "Imported {} instruments, {} samples, {} decoded PCM bytes",
        bank.instruments().len(),
        bank.samples().len(),
        bank.info().decoded_bytes
    );
}
