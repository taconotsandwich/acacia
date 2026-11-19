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
    assert_eq!(
        Keyframes::encode(&[], 3, 0.01).unwrap_err(),
        Error::InvalidInput
    );
    for components in [0, 5, usize::MAX] {
        assert_eq!(
            Keyframes::encode(&[[0.0; 4]], components, 0.01).unwrap_err(),
            Error::InvalidInput
        );
    }
    for precision in [f32::NAN, f32::INFINITY, -f32::INFINITY, -0.01] {
        assert_eq!(
            Keyframes::encode(&[[0.0; 4]], 3, precision).unwrap_err(),
            Error::InvalidInput
        );
    }
    for value in [f32::INFINITY, -f32::INFINITY, f32::NAN] {
        assert_eq!(
            Keyframes::encode(&[[value; 4]], 3, 0.01).unwrap_err(),
            Error::InvalidInput
        );
    }
    let lossless = Keyframes::encode(&[[1.0, 2.0, 3.0, 4.0]], 4, 0.0).unwrap();
    assert_eq!(lossless.key(0), Some([1.0, 2.0, 3.0, 4.0]));
}

#[cfg(feature = "authoring")]
#[test]
fn accepts_the_key_limit_and_rejects_the_next_key_before_native_encoding() {
    let mut values = vec![[1.0, 0.0, 0.0, 0.0]; 1_048_576];
    let encoded = Keyframes::encode(&values, 1, 0.01).unwrap();
    assert_eq!(encoded.len(), values.len());
    assert_eq!(encoded.key(values.len() - 1).unwrap()[0], 1.0);
    values.push([1.0, 0.0, 0.0, 0.0]);
    assert_eq!(
        Keyframes::encode(&values, 1, 0.01).unwrap_err(),
        Error::InvalidInput
    );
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
