fn vector_equal(
    left: &[u8],
    right: &[u8],
    component_count: usize,
) -> Result<bool, HashCollectionError> {
    let expected_width = component_count * std::mem::size_of::<f32>();
    if left.len() != expected_width || right.len() != expected_width {
        return Err(HashCollectionError::MalformedPayload);
    }
    for (left, right) in left.as_chunks::<4>().0.iter().zip(right.as_chunks::<4>().0) {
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
    for component in bytes.as_chunks::<4>().0 {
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
#[path = "../../tests/field_map/hash_collection/mod.rs"]
mod tests;
