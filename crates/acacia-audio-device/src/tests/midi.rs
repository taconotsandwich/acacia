use crate::*;
use acacia_audio_mixer::{
    midi::decoder::MidiDecoder, midi::decoder::MidiDecoderStatus,
    midi::message::MAX_MIDI_MESSAGE_BYTES, midi::message::MidiMessage,
};
use proptest::prelude::*;

#[path = "midi/schedule.rs"]
mod schedule;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "midi/native.rs"]
mod native;

proptest! {
    #[test]
    fn wire_decoding_is_chunk_independent_for_arbitrary_input(
        bytes in proptest::collection::vec(any::<u8>(), 0..1024),
        capacity in 3usize..64,
        width in 1usize..32,
    ) {
        let mut whole = MidiDecoder::new(capacity).unwrap();
        let mut split = MidiDecoder::new(capacity).unwrap();
        let mut expected = Vec::new();
        let mut actual = Vec::new();
        whole.push(&bytes, |message| {
            assert!(message.len() <= capacity);
            expected.push(MidiMessage::new(message).unwrap());
        });
        for chunk in bytes.chunks(width) {
            split.push(chunk, |message| actual.push(MidiMessage::new(message).unwrap()));
        }
        prop_assert_eq!(actual, expected);
        prop_assert_eq!(split.status(), whole.status());
    }
}

#[test]
fn complete_messages_validate_channel_system_lengths_and_seven_bit_data() {
    for status in 0x80..=0xef {
        let len = if matches!(status & 0xf0, 0xc0 | 0xd0) {
            2
        } else {
            3
        };
        let bytes = [status, 127, 0];
        let message = MidiMessage::new(&bytes[..len]).unwrap();
        assert_eq!(message.as_bytes(), &bytes[..len]);
        assert_eq!(message.channel(), Some(status & 0x0f));
        assert_eq!(message.status(), status);
        assert!(!message.is_sysex());
        assert!(MidiMessage::new(&bytes[..len - 1]).is_err());
        assert!(MidiMessage::new(&[status, 128, 0][..len]).is_err());
    }
    for (status, len) in [
        (0xf1, 2),
        (0xf2, 3),
        (0xf3, 2),
        (0xf6, 1),
        (0xf8, 1),
        (0xfa, 1),
        (0xfb, 1),
        (0xfc, 1),
        (0xfe, 1),
        (0xff, 1),
    ] {
        let bytes = [status, 0, 127];
        let message = MidiMessage::new(&bytes[..len]).unwrap();
        assert_eq!(message.channel(), None);
    }
    for invalid in [
        &[][..],
        &[0],
        &[0xf0],
        &[0xf4],
        &[0xf5],
        &[0xf7],
        &[0xf9],
        &[0xfd],
        &[0x90, 1, 2, 3],
        &[0xf8, 0],
        &[0xf0, 0x80, 0xf7],
        &[0xf0, 1, 2],
    ] {
        assert!(MidiMessage::new(invalid).is_err(), "{invalid:x?}");
    }
    let mut sysex = vec![0x7f; MAX_MIDI_MESSAGE_BYTES];
    sysex[0] = 0xf0;
    *sysex.last_mut().unwrap() = 0xf7;
    let message = MidiMessage::new(&sysex).unwrap();
    assert!(message.is_sysex());
    assert_eq!(message.as_bytes(), sysex);
    sysex.insert(1, 0);
    assert!(MidiMessage::new(&sysex).is_err());
}

#[test]
fn wire_decoding_preserves_running_status_sysex_and_realtime_across_all_chunk_sizes() {
    let bytes = [
        0x91, 60, 0xf8, 100, 61, 0, 0xc3, 12, 13, 0xf0, 0x7d, 1, 0xfa, 2, 0xf7, 0xf2, 1, 0xfe, 2,
        0xf6, 0xff, 0x82, 60, 64,
    ];
    let expected: Vec<Vec<u8>> = vec![
        vec![0xf8],
        vec![0x91, 60, 100],
        vec![0x91, 61, 0],
        vec![0xc3, 12],
        vec![0xc3, 13],
        vec![0xfa],
        vec![0xf0, 0x7d, 1, 2, 0xf7],
        vec![0xfe],
        vec![0xf2, 1, 2],
        vec![0xf6],
        vec![0xff],
        vec![0x82, 60, 64],
    ];
    for width in 1..=bytes.len() {
        let mut decoder = MidiDecoder::new(32).unwrap();
        let mut actual = Vec::new();
        for chunk in bytes.chunks(width) {
            decoder.push(chunk, |message| {
                MidiMessage::new(message).unwrap();
                actual.push(message.to_vec());
            });
        }
        assert_eq!(actual, expected, "chunk size {width}");
        assert_eq!(
            decoder.status(),
            MidiDecoderStatus {
                messages: expected.len() as u64,
                ..Default::default()
            }
        );
    }
}

#[test]
fn malformed_and_oversized_streams_recover_without_allocating_or_emitting_fragments() {
    let mut decoder = MidiDecoder::new(4).unwrap();
    let mut actual = [[0; 4]; 8];
    let mut sizes = [0; 8];
    let mut count = 0;
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        decoder.push(
            &[
                0, 0x90, 60, 0xf4, 1, 0xf0, 0x7d, 1, 2, 3, 0xf8, 4, 0xf7, 0x90, 61, 0xf9, 100,
                0xf0, 0x7d, 0, 0xf7, 0xf0, 0x7d, 1, 2, 0xf7, 0x80, 61, 0, 0xfd,
            ],
            |bytes| {
                actual[count][..bytes.len()].copy_from_slice(bytes);
                sizes[count] = bytes.len();
                count += 1;
            },
        );
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    let actual: Vec<_> = actual[..count]
        .iter()
        .zip(&sizes)
        .map(|(bytes, len)| &bytes[..*len])
        .collect();
    assert_eq!(
        actual,
        [
            &[0xf8][..],
            &[0x90, 61, 100],
            &[0xf0, 0x7d, 0, 0xf7],
            &[0x80, 61, 0]
        ]
    );
    assert_eq!(decoder.status().oversized, 2);
    assert_eq!(decoder.status().malformed, 6);
    assert_eq!(decoder.status().partial_bytes, 0);
    decoder.push(&[0x90, 61], |_| panic!("partial message"));
    assert_eq!(decoder.status().partial_bytes, 2);
    decoder.reset();
    decoder.push(&[100], |_| panic!("running status must be reset"));
    assert_eq!(decoder.status().malformed, 8);
}

#[test]
fn decoder_status_reset_and_invalid_limits_do_not_lose_complete_messages() {
    for limit in [0, 1, 2, MAX_MIDI_MESSAGE_BYTES + 1, usize::MAX] {
        assert!(MidiDecoder::new(limit).is_err());
    }
    let mut decoder = MidiDecoder::new(3).unwrap();
    let mut messages = Vec::new();
    decoder.push(&[0x90, 0, 0, 0xf1, 7, 60, 100, 0xf0, 1, 0xf7], |bytes| {
        messages.push(bytes.to_vec())
    });
    assert_eq!(
        messages,
        [vec![0x90, 0, 0], vec![0xf1, 7], vec![0xf0, 1, 0xf7]]
    );
    assert_eq!(
        decoder.status().malformed,
        2,
        "system common cancels running status"
    );
    decoder.reset();
    assert_eq!(decoder.status().messages, 3);
    assert_eq!(decoder.status().malformed, 2);
}
