use super::*;
use crate::tests::riff::{chunks, form, ids, u16_at, u32_at, u32s};

fn i16_at(bytes: &[u8], offset: usize) -> i16 {
    i16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

fn i32_at(bytes: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

#[test]
fn chunk_pads_odd_data_to_an_even_size() {
    assert_eq!(chunk(b"wlnk", &[1, 2, 3]), b"wlnk\x03\0\0\0\x01\x02\x03\0");
    assert_eq!(chunk(b"colh", &[4, 5]), b"colh\x02\0\0\0\x04\x05");
}

#[test]
fn list_puts_its_kind_first_inside_a_list_chunk() {
    assert_eq!(list(b"lart", &[7, 8]), b"LIST\x06\0\0\0lart\x07\x08");
}

#[test]
fn sample_options_scale_decibels_and_append_one_loop() {
    let looped = sample_options(62, -7, 3, Some((10, 20)));
    let parsed = chunks(&looped);
    assert_eq!(ids(&parsed), [*b"wsmp"]);
    let data = parsed[0].1;
    assert_eq!(data.len(), 44);
    assert_eq!((u32_at(data, 0), u16_at(data, 4), i16_at(data, 6)), (24, 62, -7));
    assert_eq!(i32_at(data, 8), 1_966_080, "3 dB in 1/655360 dB units");
    assert_eq!((u32_at(data, 12), u32_at(data, 16)), (3, 1), "options and loop count");
    assert_eq!(data[20..24], [0xa5; 4]);
    assert_eq!(u32s(&data[24..]), [20, 0, 10, 20, 0xa5a5_a5a5]);

    let unlooped = sample_options(60, 0, -2, None);
    let parsed = chunks(&unlooped);
    let data = parsed[0].1;
    assert_eq!(data.len(), 24);
    assert_eq!((i32_at(data, 8), u32_at(data, 16)), (-1_310_720, 0));
}

#[test]
fn wave_lists_options_data_and_a_mono_pcm_format() {
    let bytes = wave(16, &[1, 2, 3, 4], b"wsmp\x02\0\0\0\x09\x09");
    let top = chunks(&bytes);
    assert_eq!(ids(&top), [*b"LIST"]);
    let (kind, inner) = form(top[0].1);
    assert_eq!(kind, *b"wave");
    assert_eq!(ids(&inner), [*b"wsmp", *b"data", *b"JUNK", *b"fmt "]);
    assert_eq!(inner[0].1, [9, 9]);
    assert_eq!(inner[1].1, [1, 2, 3, 4]);
    assert_eq!(inner[2].1, [1, 2, 3]);
    let format = inner[3].1;
    assert_eq!(format.len(), 16);
    assert_eq!((u16_at(format, 0), u16_at(format, 2)), (1, 1), "PCM mono");
    assert_eq!(
        (u32_at(format, 4), u32_at(format, 8)),
        (48_000, 96_000),
        "rate and byte rate"
    );
    assert_eq!(
        (u16_at(format, 12), u16_at(format, 14)),
        (2, 16),
        "block align and bits"
    );

    let bytes = wave(24, &[], &[]);
    let top = chunks(&bytes);
    let (_, inner) = form(top[0].1);
    let format = inner[2].1;
    assert_eq!((u32_at(format, 8), u16_at(format, 12)), (144_000, 3));
}

#[test]
fn articulation_writes_each_connection_after_its_count() {
    let bytes = articulation(&[(1, 2, 3, 4, -5), (6, 7, 8, 9, 10)]);
    let top = chunks(&bytes);
    assert_eq!(ids(&top), [*b"LIST"]);
    let (kind, inner) = form(top[0].1);
    assert_eq!(kind, *b"lart");
    assert_eq!(ids(&inner), [*b"art1"]);
    let data = inner[0].1;
    assert_eq!(data.len(), 36);
    assert_eq!((u32_at(data, 0), u32_at(data, 4)), (12, 2));
    assert_eq!(data[8..12], [0xa5; 4]);
    let connection = |offset: usize| {
        (
            [0, 2, 4, 6].map(|field| u16_at(data, offset + field)),
            i32_at(data, offset + 8),
        )
    };
    assert_eq!(connection(12), ([1, 2, 3, 4], -5));
    assert_eq!(connection(24), ([6, 7, 8, 9], 10));
}

#[test]
fn region_links_its_cue_after_options_and_articulation() {
    let bytes = region(9, b"wsmp\x02\0\0\0\x01\x02", b"lart\x02\0\0\0\x03\x04");
    let top = chunks(&bytes);
    assert_eq!(ids(&top), [*b"LIST"]);
    let (kind, inner) = form(top[0].1);
    assert_eq!(kind, *b"rgn ");
    assert_eq!(ids(&inner), [*b"wsmp", *b"lart", *b"wlnk", *b"rgnh"]);
    assert_eq!(u32s(inner[2].1), [0, 1, 9]);
    let header: Vec<u16> = (0..6).map(|field| u16_at(inner[3].1, field * 2)).collect();
    assert_eq!(header, [0, 127, 64, 127, 1, 5]);
}

#[test]
fn collection_holds_the_pool_one_instrument_and_the_cue_table() {
    let regions = [b"rgn1\x01\0\0\0\x01\0".to_vec(), b"rgn2\x02\0\0\0\x02\x02".to_vec()];
    let bytes = collection(&regions, b"art \x01\0\0\0\x03\0", &[0, 40], b"wave\x01\0\0\0\x04\0");
    let riff = chunks(&bytes);
    assert_eq!(ids(&riff), [*b"RIFF"]);
    let (kind, top) = form(riff[0].1);
    assert_eq!(kind, *b"DLS ");
    assert_eq!(ids(&top), [*b"LIST", *b"JUNK", *b"LIST", *b"ptbl", *b"colh"]);

    let (pool_kind, pool) = form(top[0].1);
    assert_eq!((pool_kind, pool), (*b"wvpl", vec![(*b"wave", &[4][..])]));
    assert_eq!(top[1].1, [1, 2, 3]);

    let (instruments_kind, instruments) = form(top[2].1);
    assert_eq!((instruments_kind, ids(&instruments)), (*b"lins", vec![*b"LIST"]));
    let (instrument_kind, instrument) = form(instruments[0].1);
    assert_eq!(instrument_kind, *b"ins ");
    assert_eq!(ids(&instrument), [*b"LIST", *b"LIST", *b"art ", *b"insh"]);
    let (info_kind, info) = form(instrument[0].1);
    assert_eq!(
        (info_kind, info),
        (*b"INFO", vec![(*b"INAM", &b"test instrument\0"[..])])
    );
    let (regions_kind, listed) = form(instrument[1].1);
    assert_eq!(regions_kind, *b"lrgn");
    assert_eq!(listed, [(*b"rgn1", &[1][..]), (*b"rgn2", &[2, 2][..])]);
    assert_eq!(instrument[2].1, [3]);
    assert_eq!(u32s(instrument[3].1), [2, 0x8000_0102, 7]);

    let table = top[3].1;
    assert_eq!((u32_at(table, 0), u32_at(table, 4)), (12, 2));
    assert_eq!(table[8..12], [0xa5; 4]);
    assert_eq!(u32s(&table[12..]), [0, 40]);
    assert_eq!(u32s(top[4].1), [1]);
}

#[test]
fn simple_links_one_region_to_one_eight_bit_wave() {
    let bytes = simple();
    let riff = chunks(&bytes);
    assert_eq!(ids(&riff), [*b"RIFF"]);
    let (kind, top) = form(riff[0].1);
    assert_eq!(kind, *b"DLS ");
    assert_eq!(ids(&top), [*b"LIST", *b"JUNK", *b"LIST", *b"ptbl", *b"colh"]);

    let (_, pool) = form(top[0].1);
    assert_eq!(ids(&pool), [*b"LIST"]);
    let (wave_kind, wave) = form(pool[0].1);
    assert_eq!(wave_kind, *b"wave");
    assert_eq!(ids(&wave), [*b"data", *b"JUNK", *b"fmt "]);
    assert_eq!(wave[0].1, [0, 128, 255, 64]);
    assert_eq!(u16_at(wave[2].1, 14), 8, "bits per sample");
    assert_eq!(u32s(&top[3].1[12..]), [0], "one cue, at the start of the pool");

    let (_, instruments) = form(top[2].1);
    let (_, instrument) = form(instruments[0].1);
    let (_, regions) = form(instrument[1].1);
    assert_eq!(regions.len(), 1);
    let (region_kind, region) = form(regions[0].1);
    assert_eq!(region_kind, *b"rgn ");
    assert_eq!(ids(&region), [*b"wlnk", *b"rgnh"]);
    assert_eq!(u32_at(region[0].1, 8), 0, "the region plays cue 0");
}
