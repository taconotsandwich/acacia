use super::*;

#[test]
fn rejects_short_headers_and_impossible_lengths() {
    for length in 0..128 {
        assert!(Keyframes::from_bytes(&vec![0; length]).is_err());
    }
}

#[cfg(feature = "authoring")]
fn source() -> Vec<[f32; 4]> {
    (0..301)
        .map(|index| {
            let t = index as f32 * 0.02;
            [t.sin(), t.cos(), t * 0.1, 1.0]
        })
        .collect()
}

#[cfg(feature = "authoring")]
#[test]
fn round_trip_preserves_key_indices_and_bounds() {
    let source = source();
    for components in 1..=4 {
        let encoded = Keyframes::encode(&source, components, 0.00001).unwrap();
        assert!(encoded.as_bytes().len() < source.len() * components * 4);
        let decoded = Keyframes::from_bytes(encoded.as_bytes()).unwrap();
        assert_eq!(decoded.len(), source.len());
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

#[cfg(feature = "authoring")]
#[test]
fn rejects_rehashed_out_of_bounds_offsets() {
    let encoded = Keyframes::encode(&source(), 3, 0.00001).unwrap();
    for offset in [36, 40, 44, 48] {
        let mut bytes = encoded.as_bytes().to_vec();
        bytes[offset..offset + 4].copy_from_slice(&0xfffffffcu32.to_le_bytes());
        let hash = bytes[8..].iter().fold(2166136261u32, |hash, b| {
            (hash ^ u32::from(*b)).wrapping_mul(16777619)
        });
        bytes[4..8].copy_from_slice(&hash.to_le_bytes());
        assert!(Keyframes::from_bytes(&bytes).is_err());
    }
}

#[cfg(feature = "authoring")]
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

#[cfg(feature = "authoring")]
#[test]
fn validates_authoring_inputs() {
    assert!(Keyframes::encode(&[], 3, 0.01).is_err());
    assert!(Keyframes::encode(&[[0.0; 4]], 0, 0.01).is_err());
    assert!(Keyframes::encode(&[[0.0; 4]], 5, 0.01).is_err());
    assert!(Keyframes::encode(&[[0.0; 4]], 3, f32::NAN).is_err());
    assert!(Keyframes::encode(&[[f32::INFINITY; 4]], 3, 0.01).is_err());
}

proptest::proptest! {
    #[test]
    fn arbitrary_bytes_never_construct_unvalidated_handles(bytes in proptest::collection::vec(proptest::prelude::any::<u8>(),0..4096)) {
        if let Ok(keys)=Keyframes::from_bytes(&bytes) {
            proptest::prop_assert_eq!(keys.as_bytes(),bytes.as_slice());
            proptest::prop_assert!(keys.key(keys.len()).is_none());
        }
    }
}
