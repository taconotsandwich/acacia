use crate::memory::AudioMemoryInternal;
use crate::{AudioClipMetadata, WavMetadataInternal};
use acacia_benchmark_support::wav_fixture::{chunk, extensible_wav, metadata, wav, wav_data, words};

#[test]
fn malformed_lengths_counts_positions_and_duplicate_ids_are_rejected() {
    let source = wav(&metadata());
    for end in 0..source.len() {
        assert!(
            AudioClipMetadata::from_wav(&source[..end], 100).is_err(),
            "truncation {end}"
        );
    }
    let data = u32::from_le_bytes(*b"data");
    for extra in [
        chunk(b"cue ", &words(&[u32::MAX])),
        chunk(b"cue ", &words(&[1, 1, 0, data, 0, 0, 100])),
        chunk(b"cue ", &words(&[1, 1, 0, data, 1, 0, 0])),
        chunk(b"cue ", &words(&[2, 1, 0, data, 0, 0, 10, 1, 0, data, 0, 0, 20])),
        chunk(b"smpl", &words(&[0, 0, 0, 60, 0, 0, 0, 1, 0, 1, 0, 40, 100, 0, 0])),
        chunk(b"smpl", &words(&[0, 0, 0, 60, 0, 0, 0, 0, 1])),
    ] {
        assert!(AudioClipMetadata::from_wav(&wav(&extra), 100).is_err());
    }
}

#[test]
fn unrelated_chunks_and_bytes_outside_riff_do_not_create_metadata() {
    let mut bytes = wav(&chunk(b"LIST", b"INFO"));
    bytes.extend(metadata());
    assert_eq!(
        AudioClipMetadata::from_wav(&bytes, 100).unwrap(),
        AudioClipMetadata::default()
    );
    let mut no_pad = chunk(b"JUNK", &[1]);
    no_pad.pop();
    assert!(AudioClipMetadata::from_wav(&wav(&no_pad), 100).is_err());
}

#[test]
fn wav_metadata_preflight_and_budget_refusal_do_not_allocate_storage() {
    use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};
    for source in [wav(&metadata()), extensible_wav(0x3f, 6)] {
        let mut plan = None;
        let operations = measure_memory_operations(|| {
            plan = Some(super::plan::Plan::inspect(&source).unwrap());
        });
        assert_eq!(operations, MemoryOperations::default());
        let memory = crate::AudioMemory::default();
        memory.set_limit(Some(crate::AudioMemoryCategory::Dsp), 0).unwrap();
        let plan = plan.unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                memory.allocate_metadata(plan.working_bytes(), || plan.build(100)),
                Err(crate::AudioError::MemoryBudget { .. })
            ));
            assert!(matches!(
                AudioClipMetadata::from_wav_reader(&mut std::io::Cursor::new(&source), 100, &memory),
                Err(crate::AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!(operations, MemoryOperations::default());
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[test]
fn wav_metadata_reader_accounts_for_retention_and_skips_audio_payload_storage() {
    use acacia_benchmark_support::counting_alloc::measure_memory_operations;
    let small = wav(&metadata());
    let large = wav_data(&metadata(), &vec![0; 65_536]);
    let expected = AudioClipMetadata::from_wav(&small, 100).unwrap();
    let mut peaks = Vec::new();
    for source in [small, large] {
        let memory = crate::AudioMemory::default();
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        let mut parsed = None;
        let operations = measure_memory_operations(|| {
            parsed =
                Some(AudioClipMetadata::from_wav_reader(&mut std::io::Cursor::new(&source), 16_384, &memory).unwrap());
        });
        let parsed = parsed.unwrap();
        assert_eq!(*parsed, expected);
        let usage = memory.usage(None);
        assert_eq!(
            usage.reserved_bytes,
            operations.allocated_bytes - operations.deallocated_bytes
        );
        assert!(usage.peak_bytes > usage.reserved_bytes);
        assert_eq!(memory.samples().resident_bytes(), 0);
        peaks.push(usage.peak_bytes);
        memory.set_limit(None, usage.reserved_bytes).unwrap();
        assert!(matches!(
            AudioClipMetadata::from_wav_reader(&mut std::io::Cursor::new(&source), 16_384, &memory),
            Err(crate::AudioError::MemoryBudget { .. })
        ));
        assert_eq!(memory.usage(None).reserved_bytes, usage.reserved_bytes);
        drop(parsed);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
    assert_eq!(peaks[0], peaks[1]);
}

#[test]
fn wav_metadata_reader_admits_at_its_preparation_boundary_and_rolls_back_below_it() {
    use acacia_benchmark_support::counting_alloc::measure_memory_operations;
    let source = wav(&metadata());
    let measured = crate::AudioMemory::default();
    let parsed = AudioClipMetadata::from_wav_reader(&mut std::io::Cursor::new(&source), 100, &measured).unwrap();
    let peak = measured.usage(None).peak_bytes;
    drop(parsed);
    assert_eq!(measured.usage(None).reserved_bytes, 0);
    for category in [None, Some(crate::AudioMemoryCategory::Dsp)] {
        let memory = crate::AudioMemory::default();
        memory.set_limit(category, peak - 1).unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                AudioClipMetadata::from_wav_reader(&mut std::io::Cursor::new(&source), 100, &memory),
                Err(crate::AudioError::MemoryBudget { .. })
            ));
        });
        assert!(operations.allocations > 0);
        assert_eq!(operations.allocated_bytes, operations.deallocated_bytes);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        memory.set_limit(category, peak).unwrap();
        let parsed = AudioClipMetadata::from_wav_reader(&mut std::io::Cursor::new(&source), 100, &memory).unwrap();
        assert_eq!(parsed.cues[1].label, "Chorus");
        assert_eq!(memory.usage(None).peak_bytes, peak);
        drop(parsed);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[test]
fn wav_metadata_text_preserves_lossy_utf8_and_rejects_duplicate_orphan_labels() {
    let texts: &[&[u8]] = &[
        b"normal",
        b"\xff\xfe",
        b"\xe2\x82",
        b"a\xf0\x28\x8c\x28z",
        "唱歌".as_bytes(),
    ];
    for text in texts {
        let mut label = words(&[7]);
        label.extend_from_slice(text);
        label.push(0);
        let mut list = b"adtl".to_vec();
        list.extend(chunk(b"labl", &label));
        let mut extra = chunk(b"LIST", &list);
        extra.extend(chunk(
            b"cue ",
            &words(&[1, 7, 0, u32::from_le_bytes(*b"data"), 0, 0, 1]),
        ));
        let source = wav(&extra);
        let expected = String::from_utf8_lossy(text);
        let direct = AudioClipMetadata::from_wav(&source, 100).unwrap();
        assert_eq!(direct.cues[0].label, expected);
        let memory = crate::AudioMemory::default();
        let prepared = AudioClipMetadata::from_wav_reader(&mut std::io::Cursor::new(&source), 100, &memory).unwrap();
        assert_eq!(*prepared, direct);
        drop(prepared);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
    for kind in [b"labl", b"note"] {
        let mut text = words(&[999]);
        text.extend(b"unused\0");
        let mut list = b"adtl".to_vec();
        list.extend(chunk(kind, &text));
        list.extend(chunk(kind, &text));
        let source = wav(&chunk(b"LIST", &list));
        assert!(AudioClipMetadata::from_wav(&source, 100).is_err());
        let memory = crate::AudioMemory::default();
        assert!(AudioClipMetadata::from_wav_reader(&mut std::io::Cursor::new(&source), 100, &memory).is_err());
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[test]
fn wav_metadata_reader_refuses_growth_between_preflight_and_copy() {
    use std::io::{Read, Seek, SeekFrom};
    struct Changing<'a> {
        cursor: std::io::Cursor<&'a [u8]>,
        replacement: &'a [u8],
        starts: usize,
    }
    impl Read for Changing<'_> {
        fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
            self.cursor.read(output)
        }
    }
    impl Seek for Changing<'_> {
        fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
            if position == SeekFrom::Start(0) {
                self.starts += 1;
                if self.starts == 2 {
                    self.cursor = std::io::Cursor::new(self.replacement);
                }
            }
            self.cursor.seek(position)
        }
    }
    let first = wav(&[]);
    let second = wav(&metadata());
    let mut reader = Changing {
        cursor: std::io::Cursor::new(&first),
        replacement: &second,
        starts: 0,
    };
    let memory = crate::AudioMemory::default();
    assert!(AudioClipMetadata::from_wav_reader(&mut reader, 100, &memory).is_err());
    assert_eq!(reader.starts, 2);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn wav_metadata_reader_accepts_a_riff_with_no_chunks_but_not_a_shorter_one() {
    let empty = *b"RIFF\x04\0\0\0WAVE";
    let memory = crate::AudioMemory::default();
    let parsed = AudioClipMetadata::from_wav_reader(&mut std::io::Cursor::new(&empty), 0, &memory).unwrap();
    assert_eq!(*parsed, AudioClipMetadata::default());
    assert_eq!(*parsed, AudioClipMetadata::from_wav(&empty, 0).unwrap());
    drop(parsed);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    for length in [0, 3, 5] {
        let mut source = empty;
        source[4] = length;
        assert!(
            AudioClipMetadata::from_wav_reader(&mut std::io::Cursor::new(&source), 0, &memory).is_err(),
            "RIFF length {length}"
        );
    }
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
