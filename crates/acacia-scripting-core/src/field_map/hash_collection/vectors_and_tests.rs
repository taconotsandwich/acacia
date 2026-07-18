fn vector_equal(
    left: &[u8],
    right: &[u8],
    component_count: usize,
) -> Result<bool, HashCollectionError> {
    let expected_width = component_count * std::mem::size_of::<f32>();
    if left.len() != expected_width || right.len() != expected_width {
        return Err(HashCollectionError::MalformedPayload);
    }
    for (left, right) in left.chunks_exact(4).zip(right.chunks_exact(4)) {
        if canonical_f32(left)? != canonical_f32(right)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn hash_vector(
    hash: &mut u64,
    bytes: &[u8],
    component_count: usize,
) -> Result<(), HashCollectionError> {
    let expected_width = component_count * std::mem::size_of::<f32>();
    if bytes.len() != expected_width {
        return Err(HashCollectionError::MalformedPayload);
    }
    for component in bytes.chunks_exact(4) {
        hash_bytes(hash, &canonical_f32(component)?.to_le_bytes());
    }
    Ok(())
}

fn canonical_f32(bytes: &[u8]) -> Result<u32, HashCollectionError> {
    let bits = u32::from_le_bytes(
        bytes
            .try_into()
            .map_err(|_| HashCollectionError::MalformedPayload)?,
    );
    let value = f32::from_bits(bits);
    Ok(if value == 0.0 {
        0
    } else if value.is_nan() {
        f32::NAN.to_bits()
    } else {
        bits
    })
}

fn canonical_f64(bytes: &[u8]) -> Result<u64, HashCollectionError> {
    let bits = u64::from_le_bytes(
        bytes
            .try_into()
            .map_err(|_| HashCollectionError::MalformedPayload)?,
    );
    let value = f64::from_bits(bits);
    Ok(if value == 0.0 {
        0
    } else if value.is_nan() {
        f64::NAN.to_bits()
    } else {
        bits
    })
}

fn string_payload(bytes: &[u8]) -> Result<Option<&[u8]>, HashCollectionError> {
    let prefix = bytes
        .get(..4)
        .ok_or(HashCollectionError::MalformedPayload)?;
    let length = i32::from_le_bytes(
        prefix
            .try_into()
            .map_err(|_| HashCollectionError::MalformedPayload)?,
    );
    if length == -1 {
        return if bytes.len() == 4 {
            Ok(None)
        } else {
            Err(HashCollectionError::MalformedPayload)
        };
    }
    if length < -1 {
        return Err(HashCollectionError::MalformedPayload);
    }
    let payload = bytes
        .get(4..)
        .filter(|payload| payload.len() == length as usize)
        .ok_or(HashCollectionError::MalformedPayload)?;
    std::str::from_utf8(payload).map_err(|_| HashCollectionError::MalformedPayload)?;
    Ok(Some(payload))
}

fn hash_byte(hash: &mut u64, value: u8) {
    *hash ^= u64::from(value);
    *hash = hash.wrapping_mul(FNV_PRIME);
}

fn hash_bytes(hash: &mut u64, bytes: &[u8]) {
    for &byte in bytes {
        hash_byte(hash, byte);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dictionary(entries: &[(&[u8], &[u8])]) -> Vec<u8> {
        let mut payload = (entries.len() as i32).to_le_bytes().to_vec();
        for (key, value) in entries {
            payload.extend_from_slice(key);
            payload.extend_from_slice(value);
        }
        payload
    }

    #[test]
    fn dictionary_duplicates_keep_first_position_and_last_value() {
        let one = 1i32.to_le_bytes();
        let two = 2i32.to_le_bytes();
        let ten = 10i32.to_le_bytes();
        let twenty = 20i32.to_le_bytes();
        let thirty = 30i32.to_le_bytes();
        let payload = dictionary(&[(&one, &ten), (&two, &twenty), (&one, &thirty)]);
        let index = build_hash_collection_index(
            &payload,
            HashCollectionSpec::Dictionary {
                key_tag: DYNAMIC_TAG_I32,
                value_tag: DYNAMIC_TAG_I32,
            },
        )
        .unwrap();

        assert_eq!(index.entries.len(), 2);
        assert_eq!(index.find(&payload, &one).unwrap(), Some(0));
        assert_eq!(index.find(&payload, &two).unwrap(), Some(1));
        assert_eq!(&payload[index.entries[0].value.clone().unwrap()], &thirty);
    }

    #[test]
    fn managed_float_equality_canonicalizes_zero_and_nan() {
        let plus_zero = 0.0f32.to_le_bytes();
        let minus_zero = (-0.0f32).to_le_bytes();
        assert!(scalar_equal(DYNAMIC_TAG_F32, &plus_zero, &minus_zero).unwrap());
        assert_eq!(
            scalar_hash(DYNAMIC_TAG_F32, &plus_zero).unwrap(),
            scalar_hash(DYNAMIC_TAG_F32, &minus_zero).unwrap()
        );

        let first_nan = f32::from_bits(0x7fc0_0001).to_le_bytes();
        let second_nan = f32::from_bits(0xffc0_1234).to_le_bytes();
        assert!(scalar_equal(DYNAMIC_TAG_F32, &first_nan, &second_nan).unwrap());
        assert_eq!(
            scalar_hash(DYNAMIC_TAG_F32, &first_nan).unwrap(),
            scalar_hash(DYNAMIC_TAG_F32, &second_nan).unwrap()
        );

        let plus_zero = 0.0f64.to_le_bytes();
        let minus_zero = (-0.0f64).to_le_bytes();
        assert!(scalar_equal(DYNAMIC_TAG_F64, &plus_zero, &minus_zero).unwrap());
        assert_eq!(
            scalar_hash(DYNAMIC_TAG_F64, &plus_zero).unwrap(),
            scalar_hash(DYNAMIC_TAG_F64, &minus_zero).unwrap()
        );

        let first_nan = f64::from_bits(0x7ff8_0000_0000_0001).to_le_bytes();
        let second_nan = f64::from_bits(0xfff8_0000_0000_1234).to_le_bytes();
        assert!(scalar_equal(DYNAMIC_TAG_F64, &first_nan, &second_nan).unwrap());
        assert_eq!(
            scalar_hash(DYNAMIC_TAG_F64, &first_nan).unwrap(),
            scalar_hash(DYNAMIC_TAG_F64, &second_nan).unwrap()
        );
    }

    #[test]
    fn managed_vector_equality_canonicalizes_each_float_component() {
        fn encoded(components: &[u32]) -> Vec<u8> {
            components
                .iter()
                .flat_map(|component| component.to_le_bytes())
                .collect()
        }

        for (tag, component_count) in [
            (DYNAMIC_TAG_VECTOR2, 2),
            (DYNAMIC_TAG_VECTOR3, 3),
            (DYNAMIC_TAG_VECTOR4, 4),
            (DYNAMIC_TAG_QUATERNION, 4),
        ] {
            let mut left = vec![0.0f32.to_bits(), 0x7fc0_0001];
            let mut right = vec![(-0.0f32).to_bits(), 0xffc0_1234];
            while left.len() < component_count {
                let component = left.len() as f32 + 0.25;
                left.push(component.to_bits());
                right.push(component.to_bits());
            }
            let left = encoded(&left);
            let right = encoded(&right);

            assert!(scalar_equal(tag, &left, &right).unwrap());
            assert_eq!(
                scalar_hash(tag, &left).unwrap(),
                scalar_hash(tag, &right).unwrap()
            );

            let mut different = right.clone();
            different[0..4].copy_from_slice(&1.0f32.to_le_bytes());
            assert!(!scalar_equal(tag, &left, &different).unwrap());
        }
    }

    #[test]
    fn quaternion_collection_equality_is_component_not_rotation_equivalence() {
        fn encoded(components: [f32; 4]) -> Vec<u8> {
            components.into_iter().flat_map(f32::to_le_bytes).collect()
        }

        let quaternion = encoded([0.1, 0.2, 0.3, 0.9]);
        let negated = encoded([-0.1, -0.2, -0.3, -0.9]);
        assert!(!scalar_equal(DYNAMIC_TAG_QUATERNION, &quaternion, &negated).unwrap());
    }

    #[test]
    fn vector_hashing_rejects_wrong_wire_widths() {
        assert_eq!(
            scalar_equal(DYNAMIC_TAG_VECTOR3, &[0; 16], &[0; 16]),
            Err(HashCollectionError::MalformedPayload)
        );
        assert_eq!(
            scalar_hash(DYNAMIC_TAG_VECTOR4, &[0; 12]),
            Err(HashCollectionError::MalformedPayload)
        );
    }

    #[test]
    fn aggregate_hashing_uses_exact_canonical_wire_bytes() {
        let aggregate = |body: &[u8]| {
            let mut bytes = (body.len() as i32).to_le_bytes().to_vec();
            bytes.extend_from_slice(body);
            bytes
        };
        let first = aggregate(&[1, 2, 3, 4]);
        let same = aggregate(&[1, 2, 3, 4]);
        let different = aggregate(&[1, 2, 3, 5]);
        assert!(scalar_equal(DYNAMIC_TAG_AGGREGATE, &first, &same).unwrap());
        assert_eq!(
            scalar_hash(DYNAMIC_TAG_AGGREGATE, &first).unwrap(),
            scalar_hash(DYNAMIC_TAG_AGGREGATE, &same).unwrap()
        );
        assert!(!scalar_equal(DYNAMIC_TAG_AGGREGATE, &first, &different).unwrap());
        assert_ne!(
            scalar_hash(DYNAMIC_TAG_AGGREGATE, &first).unwrap(),
            scalar_hash(DYNAMIC_TAG_AGGREGATE, &different).unwrap()
        );
        assert_eq!(
            validate_standalone(DYNAMIC_TAG_AGGREGATE, &(-1i32).to_le_bytes(), false),
            Err(HashCollectionError::InvalidElement)
        );
    }

    #[test]
    fn malformed_and_null_payloads_are_distinct() {
        let spec = HashCollectionSpec::Set {
            element_tag: DYNAMIC_TAG_I32,
        };
        assert_eq!(
            build_hash_collection_index(&(-1i32).to_le_bytes(), spec),
            Err(HashCollectionError::NullCollection)
        );
        assert_eq!(
            build_hash_collection_index(&(-2i32).to_le_bytes(), spec),
            Err(HashCollectionError::MalformedPayload)
        );
        assert_eq!(
            build_hash_collection_index(&[0, 0, 0, 0, 9], spec),
            Err(HashCollectionError::MalformedPayload)
        );
        assert_eq!(
            build_hash_collection_index(&i32::MAX.to_le_bytes(), spec),
            Err(HashCollectionError::MalformedPayload)
        );
    }
}
