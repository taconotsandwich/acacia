use super::*;
use proptest::prelude::*;

#[path = "file_memory.rs"]
mod memory;

use acacia_benchmark_support::midi_file_fixture::{chunk, smf};

#[test]
fn running_status_preserves_channel_messages_and_end_silence() {
    let bytes = smf(
        0,
        96,
        &[&[
            0, 0x92, 60, 100, 96, 61, 90, 0, 0xc2, 7, 1, 8, 95, 0x82, 60, 0, 0, 61, 0, 96, 0xff, 0x2f, 0,
        ]],
    );
    let file = MidiFile::parse(
        &acacia_audio_core::AudioMemory::default(),
        &bytes,
        MidiFileOptions::default(),
    )
    .unwrap();
    assert_eq!(file.info().format, MidiFileFormat::SingleTrack);
    assert_eq!(file.info().division, MidiFileDivision::TicksPerQuarter(96));
    assert_eq!(file.info().sequence_count, 1);
    assert_eq!(crate::engine::file_tracks(&file)[0].duration_ticks(), 288);
    let messages: Vec<_> = crate::engine::file_tracks(&file)[0]
        .events()
        .iter()
        .filter_map(|event| {
            if let MidiFileEventKind::Channel(message) = &event.kind {
                Some(message.bytes().to_vec())
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        messages,
        vec![
            vec![0x92, 60, 100],
            vec![0x92, 61, 90],
            vec![0xc2, 7],
            vec![0xc2, 8],
            vec![0x82, 60, 0],
            vec![0x82, 61, 0]
        ]
    );
    assert_eq!(file.info().track_count, 1);
    assert_eq!(
        file.get_track(0).unwrap(),
        MidiFileTrackInfo {
            duration_ticks: 288,
            event_count: 7
        }
    );
    assert_eq!(file.get_event(0, 1).unwrap().tick, 96);
    let MidiFileEventKind::Channel(message) = &file.get_event(0, 1).unwrap().kind else {
        panic!("channel message")
    };
    assert_eq!(message.bytes(), [0x92, 61, 90]);
    let outside = invalid("track or event index is outside the file").to_string();
    assert_eq!(file.get_track(1).unwrap_err().to_string(), outside);
    assert_eq!(file.get_event(1, 0).unwrap_err().to_string(), outside);
    assert_eq!(file.get_event(0, 7).unwrap_err().to_string(), outside);
    let timeline = file.create_timeline(0, 48_000).unwrap();
    assert_eq!(
        timeline.info(),
        crate::file::MidiFileTimelineInfo {
            duration_frames: 72_000,
            sample_rate: 48_000,
            event_count: 7,
            sequence: 0
        }
    );
    assert_eq!(
        timeline.get_event(7).unwrap_err().to_string(),
        invalid("event index is outside the timeline").to_string()
    );
    assert_eq!(timeline.duration_frames(), 72_000);
    assert_eq!(
        timeline.events().map(|event| event.sample).collect::<Vec<_>>(),
        [0, 24_000, 24_000, 24_250, 48_000, 48_000, 72_000]
    );
    assert!(timeline.timed_event(timeline.event_count()).is_none());
    assert!(file.create_timeline(1, 48_000).is_err());
    assert!(file.create_timeline(0, 0).is_err());
    drop(file);
    assert_eq!(timeline.get_event(3).unwrap().event.tick, 97);
}

#[test]
fn conductor_tempo_keeps_fractional_samples_and_orders_simultaneous_tracks() {
    let bytes = smf(
        1,
        3,
        &[
            &[
                0, 0xff, 0x51, 4, 7, 0xa1, 0x20, 0x55, 1, 0xff, 0x51, 3, 3, 0xd0, 0x90, 3, 0xff, 0x2f, 0,
            ],
            &[0, 0x90, 60, 100, 1, 61, 100, 1, 62, 100, 1, 63, 100, 1, 0xff, 0x2f, 0],
            &[0, 0xff, 0x51, 3, 0x2d, 0xc6, 0xc0, 3, 0x91, 60, 100, 1, 0xff, 0x2f, 0],
        ],
    );
    let file = MidiFile::parse(
        &acacia_audio_core::AudioMemory::default(),
        &bytes,
        MidiFileOptions::default(),
    )
    .unwrap();
    let timeline = file.create_timeline(0, 10).unwrap();
    assert_eq!(timeline.duration_frames(), 4);
    let notes: Vec<_> = timeline
        .events()
        .filter(|event| matches!(event.event.kind, MidiFileEventKind::Channel(_)))
        .map(|event| (event.track, event.sample))
        .collect();
    assert_eq!(notes, [(1, 0), (1, 1), (1, 2), (1, 3), (2, 3)]);
    let at_start: Vec<_> = timeline
        .events()
        .filter(|event| event.event.tick == 0)
        .map(|event| event.track)
        .collect();
    assert_eq!(at_start, [0, 1, 2]);
}

#[test]
fn format_two_has_independent_tempos_and_sequence_lengths() {
    let bytes = smf(
        2,
        96,
        &[
            &[0, 0x90, 60, 100, 96, 0xff, 0x2f, 0],
            &[0, 0xff, 0x51, 3, 0x0f, 0x42, 0x40, 0, 0x91, 62, 100, 96, 0xff, 0x2f, 0],
        ],
    );
    let file = MidiFile::parse(
        &acacia_audio_core::AudioMemory::default(),
        &bytes,
        MidiFileOptions::default(),
    )
    .unwrap();
    assert_eq!(file.info().sequence_count, 2);
    let first = file.create_timeline(0, 48_000).unwrap();
    let second = file.create_timeline(1, 48_000).unwrap();
    assert_eq!(first.duration_frames(), 24_000);
    assert_eq!(second.duration_frames(), 48_000);
    assert!(first.events().all(|event| event.track == 0));
    assert!(second.events().all(|event| event.track == 1));
    assert_eq!(second.info().sequence, 1);
    assert_eq!(second.sample_rate(), 48_000);
    assert!(file.create_timeline(2, 48_000).is_err());
}

#[test]
fn smpte_uses_fixed_time_and_exact_drop_frame_ratio() {
    for (rate, ticks, expected) in [
        (-24i8, 240u16, 30_000),
        (-25, 250, 30_000),
        (-29, 300, 30_030),
        (-30, 300, 30_000),
    ] {
        let division = u16::from_be_bytes([rate as u8, 10]);
        let mut track = vec![0, 0xff, 0x51, 3, 0x0f, 0x42, 0x40];
        track.extend_from_slice(&[(ticks >> 7) as u8 | 0x80, (ticks & 0x7f) as u8, 0xff, 0x2f, 0]);
        let file = MidiFile::parse(
            &acacia_audio_core::AudioMemory::default(),
            &smf(0, division, &[&track]),
            MidiFileOptions::default(),
        )
        .unwrap();
        assert_eq!(file.create_timeline(0, 30_000).unwrap().duration_frames(), expected);
    }
}

#[test]
fn timed_sysex_packets_escape_bytes_and_unknown_metadata_are_preserved() {
    let bytes = smf(
        0,
        100,
        &[&[
            0, 0xf0, 3, 0x43, 0x12, 0, 0x81, 0x48, 0xf7, 3, 0x43, 0x12, 0, 100, 0xf7, 2, 0x43, 0xf7, 0, 0xf7, 4, 0xf8,
            0xf2, 0, 1, 0, 0xff, 0x70, 3, 0xff, 0x80, 0, 0, 0xff, 0x2f, 0,
        ]],
    );
    let file = MidiFile::parse(
        &acacia_audio_core::AudioMemory::default(),
        &bytes,
        MidiFileOptions::default(),
    )
    .unwrap();
    let events = crate::engine::file_tracks(&file)[0].events();
    assert_eq!(
        events.iter().map(|event| event.tick).collect::<Vec<_>>(),
        [0, 200, 300, 300, 300, 300]
    );
    assert_eq!(
        events[0].kind,
        MidiFileEventKind::SystemExclusive {
            starts_message: true,
            data: Box::new([0x43, 0x12, 0]),
        }
    );
    assert_eq!(
        events[3].kind,
        MidiFileEventKind::SystemExclusive {
            starts_message: false,
            data: Box::new([0xf8, 0xf2, 0, 1]),
        }
    );
    assert_eq!(
        events[4].kind,
        MidiFileEventKind::Meta {
            kind: 0x70,
            data: Box::new([0xff, 0x80, 0]),
        }
    );
    assert_eq!(
        file.create_timeline(0, 48_000).unwrap().get_event(1).unwrap().sample,
        48_000
    );
}

#[test]
fn sample_clock_overflow_is_reported_without_losing_the_file() {
    let file = MidiFile::parse(
        &acacia_audio_core::AudioMemory::default(),
        &smf(
            0,
            1,
            &[&[
                0, 0xff, 0x51, 3, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f, 0xff, 0x2f, 0,
            ]],
        ),
        MidiFileOptions::default(),
    )
    .unwrap();
    assert!(file.create_timeline(0, u32::MAX).is_err());
    assert!(file.create_timeline(0, 48_000).is_ok());
    assert_eq!(crate::engine::file_tracks(&file)[0].duration_ticks(), 0x0fff_ffff);
}

#[test]
fn header_extensions_and_odd_length_unknown_chunks_are_skipped() {
    let mut bytes = Vec::new();
    chunk(&mut bytes, b"MThd", &[0, 0, 0, 1, 0, 96, 9, 8]);
    chunk(&mut bytes, b"JUNK", &[1, 2, 3]);
    chunk(&mut bytes, b"MTrk", &[0, 0xff, 0x2f, 2, 9, 8]);
    chunk(&mut bytes, b"TAIL", &[]);
    assert_eq!(
        crate::engine::file_tracks(
            &MidiFile::parse(
                &acacia_audio_core::AudioMemory::default(),
                &bytes,
                MidiFileOptions::default()
            )
            .unwrap()
        )[0]
        .events()
        .len(),
        1
    );
}

#[test]
fn malformed_tracks_and_cancellation_of_running_status_are_rejected() {
    for track in [
        &[][..],
        &[0, 60, 100],
        &[0, 0x90, 60, 100],
        &[0, 0xf8, 0, 0xff, 0x2f, 0],
        &[0, 0xff, 0x2f, 0, 0],
        &[0x81, 0x80, 0x80, 0x80, 0, 0xff, 0x2f, 0],
        &[0, 0x90, 60, 100, 0, 0xff, 1, 0, 0, 61, 100, 0, 0xff, 0x2f, 0],
        &[0, 0x90, 60, 100, 0, 0xf7, 1, 0xf8, 0, 61, 100, 0, 0xff, 0x2f, 0],
        &[0, 0xf0, 1, 0x43, 0, 0xff, 0x2f, 0],
        &[0, 0xf0, 1, 0x43, 0, 0x90, 60, 100, 0, 0xff, 0x2f, 0],
        &[0, 0xf0, 1, 0x43, 0, 0xf0, 1, 0xf7, 0, 0xff, 0x2f, 0],
        &[0, 0xff, 0x51, 2, 1, 2, 0, 0xff, 0x2f, 0],
        &[0, 0xff, 0x51, 3, 0, 0, 0, 0, 0xff, 0x2f, 0],
        &[0, 0xff, 0x80, 0, 0, 0xff, 0x2f, 0],
        &[0, 0x90, 0x80, 100, 0, 0xff, 0x2f, 0],
    ] {
        assert!(
            MidiFile::parse(
                &acacia_audio_core::AudioMemory::default(),
                &smf(0, 96, &[track]),
                MidiFileOptions::default()
            )
            .is_err(),
            "{track:x?}"
        );
    }
}

#[test]
fn truncation_and_file_track_event_budgets_fail_before_unbounded_allocation() {
    let bytes = smf(0, 96, &[&[0, 0x90, 60, 100, 0, 0xff, 0x2f, 0]]);
    for end in 0..bytes.len() {
        assert!(
            MidiFile::parse(
                &acacia_audio_core::AudioMemory::default(),
                &bytes[..end],
                MidiFileOptions::default()
            )
            .is_err(),
            "{end}"
        );
    }
    for options in [
        MidiFileOptions {
            max_bytes: bytes.len() as u32 - 1,
            ..Default::default()
        },
        MidiFileOptions {
            max_events: 1,
            ..Default::default()
        },
        MidiFileOptions {
            max_tracks: 0,
            ..Default::default()
        },
        MidiFileOptions {
            max_bytes: u32::MAX,
            ..Default::default()
        },
        MidiFileOptions {
            max_events: u32::MAX,
            ..Default::default()
        },
    ] {
        assert!(MidiFile::parse(&acacia_audio_core::AudioMemory::default(), &bytes, options).is_err());
    }
    let multiple = smf(1, 96, &[&[0, 0xff, 0x2f, 0], &[0, 0xff, 0x2f, 0]]);
    assert!(
        MidiFile::parse(
            &acacia_audio_core::AudioMemory::default(),
            &multiple,
            MidiFileOptions {
                max_tracks: 1,
                ..Default::default()
            }
        )
        .is_err()
    );
    for division in [0, 0xe000, 0xe800, 0xe601] {
        assert!(
            MidiFile::parse(
                &acacia_audio_core::AudioMemory::default(),
                &smf(0, division, &[&[0, 0xff, 0x2f, 0]]),
                MidiFileOptions::default()
            )
            .is_err()
        );
    }
    let mut fewer = bytes.clone();
    fewer[10..12].copy_from_slice(&2u16.to_be_bytes());
    fewer[9] = 1;
    assert!(
        MidiFile::parse(
            &acacia_audio_core::AudioMemory::default(),
            &fewer,
            MidiFileOptions::default()
        )
        .is_err()
    );
    let mut extra = bytes;
    chunk(&mut extra, b"MTrk", &[0, 0xff, 0x2f, 0]);
    assert!(
        MidiFile::parse(
            &acacia_audio_core::AudioMemory::default(),
            &extra,
            MidiFileOptions::default()
        )
        .is_err()
    );
}

proptest! {
    #[test]
    fn arbitrary_track_bytes_never_panic_or_produce_a_decreasing_timeline(
        track in proptest::collection::vec(any::<u8>(),0..2048),
        sample_rate in 1u32..192_001,
    ) {
        if let Ok(file) = MidiFile::parse(&acacia_audio_core::AudioMemory::default(), &smf(0,96,&[&track]), MidiFileOptions::default()) {
            let timeline = file.create_timeline(0,sample_rate).unwrap();
            let samples: Vec<_> = timeline.events().map(|event| event.sample).collect();
            prop_assert!(samples.windows(2).all(|pair| pair[0] <= pair[1]));
            prop_assert_eq!(samples.last().copied(), Some(timeline.duration_frames()));
        }
    }
}
