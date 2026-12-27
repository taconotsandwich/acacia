use acacia_benchmark_support::allocations_during;
use acacia_core::AssetId;
use acacia_loader::{AssetLoader, LoadContext};
use proptest::prelude::*;

use crate::clip::AnimationClip3DLoader;
use crate::clip::acl_keyframes::{AclCodecError, Keyframes, MAX_BYTES, MAX_KEYS};

use super::acl_v10_fixtures::{
    V10_CLIP_BYTES, V10_CLIP_ROT_SAMPLES, V10_CLIP_SAMPLE_TIMES, V10_CLIP_SC_SAMPLES, V10_CLIP_TR_SAMPLES, V10_FIXTURES,
};

fn rehash(bytes: &mut [u8]) {
    let size = bytes.len() as u32;
    bytes[..4].copy_from_slice(&size.to_le_bytes());
    let hash = bytes[8..].iter().fold(2_166_136_261_u32, |hash, byte| {
        (hash ^ u32::from(*byte)).wrapping_mul(16_777_619)
    });
    bytes[4..8].copy_from_slice(&hash.to_le_bytes());
}

fn mutate_u32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    rehash(bytes);
}

fn source() -> Vec<[f32; 4]> {
    (0..301)
        .map(|index| {
            let t = index as f32 * 0.02;
            [t.sin(), t.cos(), t * 0.1, 1.0]
        })
        .collect()
}

#[test]
fn rejects_short_headers_and_impossible_lengths() {
    for length in 0..128 {
        assert_eq!(
            Keyframes::from_bytes(&vec![0; length]).unwrap_err(),
            AclCodecError::InvalidData
        );
    }
}

#[test]
fn round_trip_preserves_key_indices_and_bounds() {
    let source = source();
    for components in 1..=4 {
        let encoded = Keyframes::encode(&source, components, 0.00001).unwrap();
        assert_eq!(u16::from_le_bytes([encoded.as_bytes()[12], encoded.as_bytes()[13]]), 13);
        assert!(encoded.as_bytes().len() < source.len() * components * 4);
        let decoded = Keyframes::from_bytes(encoded.as_bytes()).unwrap();
        assert_eq!(decoded.len(), source.len());
        assert!(!decoded.is_empty());
        assert_eq!(decoded.components(), components);
        for (index, expected) in source.iter().enumerate() {
            let value = decoded.key(index).unwrap();
            for component in 0..components {
                assert!((value[component] - expected[component]).abs() <= 0.000011);
            }
        }
        assert!(decoded.key(source.len()).is_none());
        assert!(decoded.key(usize::MAX).is_none());
    }
}

#[test]
fn opens_stored_v10_keyframe_fixtures_and_serialized_clip() {
    for fixture in V10_FIXTURES {
        assert_eq!(
            u16::from_le_bytes([fixture.bytes[12], fixture.bytes[13]]),
            10,
            "{}",
            fixture.name
        );
        let decoded = Keyframes::from_bytes(fixture.bytes).expect(fixture.name);
        assert_eq!(decoded.len(), fixture.expected.len(), "{}", fixture.name);
        assert_eq!(decoded.components(), fixture.components, "{}", fixture.name);
        assert_eq!(decoded.as_bytes(), fixture.bytes, "{}", fixture.name);
        for (index, expected) in fixture.expected.iter().enumerate() {
            let actual = decoded.key(index).expect("valid v10 key");
            for component in 0..fixture.components {
                if fixture.lossless {
                    assert_eq!(
                        actual[component].to_bits(),
                        expected[component].to_bits(),
                        "{} key {index} component {component}",
                        fixture.name
                    );
                } else {
                    assert!(
                        (actual[component] - expected[component]).abs() <= 1e-6,
                        "{} key {index} component {component}: got {}, expected {}",
                        fixture.name,
                        actual[component],
                        expected[component]
                    );
                }
            }
            for &unused in &actual[fixture.components..] {
                assert_eq!(unused, 0.0);
            }
        }
        assert!(decoded.key(fixture.expected.len()).is_none());
    }

    let mut ctx = LoadContext::new(AssetId::new());
    let clip = AnimationClip3DLoader
        .load(V10_CLIP_BYTES, &mut ctx)
        .expect("v10 clip must open");
    let resident = clip.tracks.resident().expect("resident tracks");
    assert_eq!(resident.bones.len(), 1);
    let bone = &resident.bones[0];
    assert!(acacia_curve::engine::curve_is_compressed(&bone.translations));
    assert!(acacia_curve::engine::curve_is_compressed(&bone.rotations));
    assert!(acacia_curve::engine::curve_is_compressed(&bone.scales));
    for (idx, &time) in V10_CLIP_SAMPLE_TIMES.iter().enumerate() {
        let tr = bone.translations.sample(time).to_array();
        let rot = bone.rotations.sample(time).to_array();
        let sc = bone.scales.sample(time).to_array();
        for c in 0..3 {
            assert!((tr[c] - V10_CLIP_TR_SAMPLES[idx][c]).abs() <= 1e-6);
            assert_eq!(sc[c].to_bits(), V10_CLIP_SC_SAMPLES[idx][c].to_bits());
        }
        for c in 0..4 {
            assert!((rot[c] - V10_CLIP_ROT_SAMPLES[idx][c]).abs() <= 1e-6);
        }
    }
}

#[test]
fn key_read_allocates_nothing_for_v10_and_v13() {
    let v13_quant = Keyframes::encode(&source(), 3, 1e-3).unwrap();
    let v13_const = Keyframes::encode(&[[2.0, -1.0, 0.5, 0.0]; 8], 3, 1e-3).unwrap();
    let v13_lossless = Keyframes::encode(&source()[..8], 4, 0.0).unwrap();
    let v10_quant = Keyframes::from_bytes(V10_FIXTURES[2].bytes).unwrap();
    let v10_const = Keyframes::from_bytes(V10_FIXTURES[4].bytes).unwrap();
    let v10_lossless = Keyframes::from_bytes(V10_FIXTURES[5].bytes).unwrap();
    for keys in [v13_quant, v13_const, v13_lossless, v10_quant, v10_const, v10_lossless] {
        let (value, allocs) = allocations_during(|| keys.key(keys.len() / 2));
        assert!(value.is_some());
        assert_eq!(allocs, 0);
    }
}

#[test]
fn rejects_damaged_canonical_headers_for_both_v10_and_v13() {
    let v13_quant = Keyframes::encode(&source()[..32], 3, 1e-3).unwrap();
    let v13_const = Keyframes::encode(&[[1.0, 2.0, 3.0, 0.0]; 8], 3, 1e-3).unwrap();
    let v13_lossless = Keyframes::encode(&source()[..4], 3, 0.0).unwrap();
    let bases: &[(&str, &[u8])] = &[
        ("v10_quant", V10_FIXTURES[2].bytes),
        ("v10_const", V10_FIXTURES[4].bytes),
        ("v10_lossless", V10_FIXTURES[5].bytes),
        ("v13_quant", v13_quant.as_bytes()),
        ("v13_const", v13_const.as_bytes()),
        ("v13_lossless", v13_lossless.as_bytes()),
    ];

    for &(label, base) in bases {
        assert!(Keyframes::from_bytes(base).is_ok(), "{label}");

        // Every strict truncation fails.
        for length in 0..base.len() {
            assert!(
                Keyframes::from_bytes(&base[..length]).is_err(),
                "{label} trunc {length}"
            );
        }

        // Trailing bytes fail even when declared size and hash are updated or left alone.
        let mut with_tail = base.to_vec();
        with_tail.push(0);
        assert!(Keyframes::from_bytes(&with_tail).is_err(), "{label} raw tail");
        rehash(&mut with_tail);
        assert!(Keyframes::from_bytes(&with_tail).is_err(), "{label} rehashed tail");

        // Hash mismatch without rehash fails.
        let mut bad_hash = base.to_vec();
        bad_hash[base.len() - 1] ^= 1;
        assert!(Keyframes::from_bytes(&bad_hash).is_err(), "{label} bad hash");

        // Non-v10/v13 versions (including ACL v2.0 = 7, 11, 12) fail even when rehashed.
        for bad_version in [0_u16, 7, 9, 11, 12, 14, u16::MAX] {
            let mut bad = base.to_vec();
            bad[12..14].copy_from_slice(&bad_version.to_le_bytes());
            rehash(&mut bad);
            assert!(Keyframes::from_bytes(&bad).is_err(), "{label} ver {bad_version}");
        }

        // Unsupported algorithm, track_type (including Vector4f = 4), num_tracks != 1,
        // sample_rate != 1.0, misc_packed != 0, wrong bits_per_frame, and non-canonical offsets fail.
        let mut bad_alg = base.to_vec();
        bad_alg[14] = 1;
        rehash(&mut bad_alg);
        assert!(Keyframes::from_bytes(&bad_alg).is_err(), "{label} bad alg");

        for bad_type in [4_u8, 12, 14, 15, 255] {
            let mut bad = base.to_vec();
            bad[15] = bad_type;
            rehash(&mut bad);
            assert!(Keyframes::from_bytes(&bad).is_err(), "{label} bad type {bad_type}");
        }

        for bad_tracks in [0_u32, 2, 16] {
            let mut bad = base.to_vec();
            mutate_u32(&mut bad, 16, bad_tracks);
            assert!(Keyframes::from_bytes(&bad).is_err(), "{label} bad tracks {bad_tracks}");
        }

        for bad_count in [0_u32, (MAX_KEYS + 1) as u32, u32::MAX] {
            let mut bad = base.to_vec();
            mutate_u32(&mut bad, 20, bad_count);
            assert!(Keyframes::from_bytes(&bad).is_err(), "{label} bad count {bad_count}");
        }

        for bad_rate in [0.0_f32, 0.5, 2.0, 30.0, -1.0, f32::NAN, f32::INFINITY] {
            let mut bad = base.to_vec();
            mutate_u32(&mut bad, 24, bad_rate.to_bits());
            assert!(Keyframes::from_bytes(&bad).is_err(), "{label} bad rate {bad_rate}");
        }

        for bad_misc in [1_u32, 1 << 30, u32::MAX] {
            let mut bad = base.to_vec();
            mutate_u32(&mut bad, 28, bad_misc);
            assert!(Keyframes::from_bytes(&bad).is_err(), "{label} bad misc {bad_misc}");
        }

        let mut bad_bpf = base.to_vec();
        let cur_bpf = u32::from_le_bytes([bad_bpf[32], bad_bpf[33], bad_bpf[34], bad_bpf[35]]);
        mutate_u32(&mut bad_bpf, 32, cur_bpf.wrapping_add(1));
        assert!(Keyframes::from_bytes(&bad_bpf).is_err(), "{label} bad bits_per_frame");

        for offset in [36_usize, 40, 44, 48] {
            for delta in [1_u32, 4, 0xffff_fffc] {
                let mut bad = base.to_vec();
                let cur = u32::from_le_bytes([bad[offset], bad[offset + 1], bad[offset + 2], bad[offset + 3]]);
                let next = if delta == 0xffff_fffc {
                    delta
                } else {
                    cur.wrapping_add(delta)
                };
                mutate_u32(&mut bad, offset, next);
                assert!(Keyframes::from_bytes(&bad).is_err(), "{label} offset {offset}");
            }
        }

        for bad_rate in 25_u8..=255 {
            let mut bad = base.to_vec();
            bad[52] = bad_rate;
            rehash(&mut bad);
            assert!(Keyframes::from_bytes(&bad).is_err(), "{label} rate {bad_rate}");
        }
    }
}

#[test]
fn rejects_non_finite_constants_ranges_and_decoded_values() {
    // Non-finite constant value (rate = 0).
    let const_base = Keyframes::encode(&[[1.0, 2.0, 3.0, 0.0]; 8], 3, 1e-3).unwrap();
    for bad_float in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut bad = const_base.as_bytes().to_vec();
        mutate_u32(&mut bad, 56, bad_float.to_bits());
        assert!(Keyframes::from_bytes(&bad).is_err());
    }

    // Non-finite range min/extent and finite range whose min + extent overflows to infinity.
    let quant_base = Keyframes::encode(&source()[..32], 3, 1e-3).unwrap();
    for (min, ext) in [
        (f32::NAN, 1.0),
        (0.0, f32::INFINITY),
        (f32::MAX, f32::MAX),
        (f32::MIN, -f32::MAX),
    ] {
        let mut bad = quant_base.as_bytes().to_vec();
        bad[56..60].copy_from_slice(&min.to_le_bytes());
        bad[68..72].copy_from_slice(&ext.to_le_bytes());
        rehash(&mut bad);
        assert!(Keyframes::from_bytes(&bad).is_err());
    }

    // Raw f32 (rate = 24) animated sample with NaN or Inf bit pattern (big-endian bitstream).
    let raw_base = Keyframes::encode(&source()[..4], 1, 0.0).unwrap();
    assert_eq!(raw_base.as_bytes()[52], 24);
    for bad_float in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut bad = raw_base.as_bytes().to_vec();
        bad[56..60].copy_from_slice(&bad_float.to_be_bytes());
        rehash(&mut bad);
        assert!(Keyframes::from_bytes(&bad).is_err());
    }
}

#[test]
fn byte_mutation_and_truncation_sweep_never_panics_or_admits_non_canonical_payloads() {
    let v13_quant = Keyframes::encode(&source()[..16], 3, 1e-3).unwrap();
    let v13_lossless = Keyframes::encode(&source()[..8], 2, 0.0).unwrap();
    for base in [
        V10_FIXTURES[0].bytes,
        V10_FIXTURES[2].bytes,
        V10_FIXTURES[5].bytes,
        v13_quant.as_bytes(),
        v13_lossless.as_bytes(),
    ] {
        for at in 0..base.len() {
            for value in [0_u8, 1, 0x7f, 0x80, 0xff] {
                for cut in [false, true] {
                    for do_rehash in [false, true] {
                        let mut mutated = base.to_vec();
                        if mutated[at] == value && !cut {
                            continue;
                        }
                        mutated[at] = value;
                        if cut {
                            mutated.truncate(at + 1);
                        }
                        if do_rehash && mutated.len() > 8 {
                            rehash(&mut mutated);
                        }
                        if let Ok(keys) = Keyframes::from_bytes(&mutated) {
                            let b = keys.as_bytes();
                            assert_eq!(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize, b.len());
                            let ver = u16::from_le_bytes([b[12], b[13]]);
                            assert!(ver == 10 || ver == 13);
                            assert_eq!(b[14], 0);
                            assert!(b[15] <= 3);
                            assert_eq!(u32::from_le_bytes([b[16], b[17], b[18], b[19]]), 1);
                            assert_eq!(f32::from_le_bytes([b[24], b[25], b[26], b[27]]), 1.0);
                            assert_eq!(u32::from_le_bytes([b[28], b[29], b[30], b[31]]), 0);
                            assert!(b[52] <= 24);
                            for idx in 0..keys.len() {
                                let k = keys.key(idx).expect("validated key");
                                assert!(k[..keys.components()].iter().all(|v| v.is_finite()));
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn clones_keep_storage_alive_across_threads() {
    let encoded = Keyframes::encode(&source(), 4, 0.00001).unwrap();
    let expected = encoded.key(180).unwrap();
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let copy = encoded.clone();
            std::thread::spawn(move || {
                for _ in 0..1000 {
                    assert_eq!(copy.key(180), Some(expected));
                }
            })
        })
        .collect();
    drop(encoded);
    for thread in threads {
        thread.join().unwrap();
    }
}

#[test]
fn validates_authoring_inputs() {
    assert_eq!(
        Keyframes::encode(&[], 3, 0.01).unwrap_err(),
        AclCodecError::InvalidInput
    );
    for components in [0, 5, usize::MAX] {
        assert_eq!(
            Keyframes::encode(&[[0.0; 4]], components, 0.01).unwrap_err(),
            AclCodecError::InvalidInput
        );
    }
    for precision in [f32::NAN, f32::INFINITY, -f32::INFINITY, -0.01] {
        assert_eq!(
            Keyframes::encode(&[[0.0; 4]], 3, precision).unwrap_err(),
            AclCodecError::InvalidInput
        );
    }
    for value in [f32::INFINITY, -f32::INFINITY, f32::NAN] {
        assert_eq!(
            Keyframes::encode(&[[value; 4]], 3, 0.01).unwrap_err(),
            AclCodecError::InvalidInput
        );
    }
    let lossless = Keyframes::encode(&[[1.0, 2.0, 3.0, 4.0]], 4, 0.0).unwrap();
    assert_eq!(lossless.key(0), Some([1.0, 2.0, 3.0, 4.0]));
}

#[test]
fn accepts_the_key_limit_and_rejects_the_next_key() {
    let mut values = vec![[1.0, 0.0, 0.0, 0.0]; MAX_KEYS];
    let encoded = Keyframes::encode(&values, 1, 0.01).unwrap();
    assert_eq!(encoded.len(), values.len());
    assert_eq!(encoded.key(values.len() - 1).unwrap()[0], 1.0);
    values.push([1.0, 0.0, 0.0, 0.0]);
    assert_eq!(
        Keyframes::encode(&values, 1, 0.01).unwrap_err(),
        AclCodecError::InvalidInput
    );
}

#[test]
fn deserialize_rejects_oversized_byte_sequence_without_unbounded_allocation() {
    use serde::Deserialize;
    use serde::de::{SeqAccess, value::Error as DeError};

    struct OversizedSeq {
        remaining: usize,
        hint: Option<usize>,
    }

    impl<'de> SeqAccess<'de> for OversizedSeq {
        type Error = DeError;

        fn next_element_seed<T: serde::de::DeserializeSeed<'de>>(
            &mut self,
            seed: T,
        ) -> Result<Option<T::Value>, Self::Error> {
            if self.remaining == 0 {
                return Ok(None);
            }
            self.remaining -= 1;
            seed.deserialize(serde::de::value::U8Deserializer::new(0)).map(Some)
        }

        fn size_hint(&self) -> Option<usize> {
            self.hint
        }
    }

    struct SeqOnlyDeserializer {
        remaining: usize,
        hint: Option<usize>,
    }

    impl<'de> serde::Deserializer<'de> for SeqOnlyDeserializer {
        type Error = DeError;

        fn deserialize_any<V: serde::de::Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
            visitor.visit_seq(OversizedSeq {
                remaining: self.remaining,
                hint: self.hint,
            })
        }

        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
            bytes byte_buf option unit unit_struct newtype_struct seq tuple
            tuple_struct map struct enum identifier ignored_any
        }
    }

    // Rejects immediately when size_hint exceeds MAX_BYTES, without reading elements.
    assert!(
        Keyframes::deserialize(SeqOnlyDeserializer {
            remaining: 0,
            hint: Some(MAX_BYTES + 1),
        })
        .is_err()
    );
    // Rejects when an unhinted stream emits more than MAX_BYTES elements.
    assert!(
        Keyframes::deserialize(SeqOnlyDeserializer {
            remaining: MAX_BYTES + 1,
            hint: None,
        })
        .is_err()
    );
}

proptest! {
    #[test]
    fn arbitrary_bytes_never_construct_unvalidated_handles(
        bytes in proptest::collection::vec(any::<u8>(), 0..4096)
    ) {
        if let Ok(keys) = Keyframes::from_bytes(&bytes) {
            prop_assert_eq!(keys.as_bytes(), bytes.as_slice());
            prop_assert!(keys.key(keys.len()).is_none());
        }
    }
}
