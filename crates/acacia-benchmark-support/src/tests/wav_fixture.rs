use super::*;
use crate::tests::riff::{chunks, form, ids, u16_at, u32_at, u32s};

#[test]
fn chunk_pads_odd_data_to_an_even_size() {
    assert_eq!(chunk(b"abcd", &[1, 2, 3]), b"abcd\x03\0\0\0\x01\x02\x03\0");
    assert_eq!(chunk(b"efgh", &[4, 5]), b"efgh\x02\0\0\0\x04\x05");
}

#[test]
fn words_are_little_endian() {
    assert_eq!(words(&[1, 0x0403_0201]), [1, 0, 0, 0, 1, 2, 3, 4]);
}

#[test]
fn wav_data_writes_a_pcm_format_then_the_data_then_the_extra_bytes() {
    let bytes = wav_data(b"cue \x04\0\0\0\x09\x09\x09\x09", &[5, 6, 7, 8]);
    let riff = chunks(&bytes);
    assert_eq!(ids(&riff), [*b"RIFF"]);
    let (kind, inner) = form(riff[0].1);
    assert_eq!(kind, *b"WAVE");
    assert_eq!(ids(&inner), [*b"JUNK", *b"fmt ", *b"data", *b"cue "]);
    assert_eq!(inner[0].1, [1, 2, 3]);
    let format = inner[1].1;
    assert_eq!(format.len(), 16);
    assert_eq!((u16_at(format, 0), u16_at(format, 2)), (1, 2), "PCM stereo");
    assert_eq!(
        (u32_at(format, 4), u32_at(format, 8)),
        (1000, 4000),
        "rate and byte rate"
    );
    assert_eq!(
        (u16_at(format, 12), u16_at(format, 14)),
        (4, 16),
        "block align and bits"
    );
    assert_eq!(inner[2].1, [5, 6, 7, 8]);
    assert_eq!(inner[3].1, [9; 4]);
}

#[test]
fn wav_holds_400_bytes_of_silence() {
    let bytes = wav(&[]);
    let riff = chunks(&bytes);
    let (_, inner) = form(riff[0].1);
    assert_eq!(ids(&inner), [*b"JUNK", *b"fmt ", *b"data"]);
    assert_eq!(inner[2].1, [0; 400]);
}

#[test]
fn metadata_labels_cue_seven_and_loops_it() {
    let data = u32::from_le_bytes(*b"data");
    let bytes = metadata();
    let top = chunks(&bytes);
    assert_eq!(ids(&top), [*b"LIST", *b"cue ", *b"smpl"]);
    let (kind, list) = form(top[0].1);
    assert_eq!(kind, *b"adtl");
    assert_eq!(ids(&list), [*b"labl", *b"note"]);
    assert_eq!(list[0].1, b"\x07\0\0\0Chorus\0");
    assert_eq!(list[1].1, b"\x07\0\0\0Sing\0");
    assert_eq!(u32s(top[1].1), [2, 7, 999, data, 0, 0, 40, 3, 0, data, 0, 0, 10]);
    let looped_from_40_to_79 = [0, 0, 0, 60, 0, 0, 0, 2, 0, 7, 0, 40, 79, 0, 0, 8, 1, 20, 29, 1 << 31, 3];
    assert_eq!(u32s(top[2].1), looped_from_40_to_79);
}

#[test]
fn extensible_wav_holds_sixteen_float_frames_of_every_channel() {
    let bytes = extensible_wav(0x3f, 6);
    let riff = chunks(&bytes);
    assert_eq!(ids(&riff), [*b"RIFF"]);
    let (kind, inner) = form(riff[0].1);
    assert_eq!(kind, *b"WAVE");
    assert_eq!(ids(&inner), [*b"fmt ", *b"data"]);
    let format = inner[0].1;
    assert_eq!(format.len(), 40);
    assert_eq!(
        (u16_at(format, 0), u16_at(format, 2)),
        (0xfffe, 6),
        "extensible, six channels"
    );
    assert_eq!(
        (u32_at(format, 4), u32_at(format, 8)),
        (48_000, 1_152_000),
        "rate and byte rate"
    );
    assert_eq!(
        (u16_at(format, 12), u16_at(format, 14)),
        (24, 32),
        "block align and bits"
    );
    assert_eq!(
        (u16_at(format, 16), u16_at(format, 18)),
        (22, 32),
        "extension size and valid bits"
    );
    assert_eq!(
        (u32_at(format, 20), u16_at(format, 24)),
        (0x3f, 3),
        "mask and float subformat"
    );
    assert_eq!(format[26..], [0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]);
    let (samples, rest) = inner[1].1.as_chunks::<4>();
    assert!(rest.is_empty());
    let samples: Vec<f32> = samples.iter().map(|sample| f32::from_le_bytes(*sample)).collect();
    assert_eq!(samples.len(), 96);
    assert_eq!(samples[..3], [0.0, 0.0078125, 0.015625]);
    assert_eq!(samples[95], 0.7421875);
}
