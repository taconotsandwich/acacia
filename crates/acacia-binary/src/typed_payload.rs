//! Typed payload codec for Acacia's `.acaciadata` baked-asset envelope.
//!
//! This is the second payload form alongside [`crate::binary_value`]. Use the
//! value tree for authored-shaped data with named, heterogeneous fields, and
//! this directly serialized form for bulk numeric data with fixed-width floats
//! and typed arrays. Its distinct magic makes the wrong decoder fail before it
//! can misread the payload.

use alloc::format;
use alloc::string::ToString;
#[cfg(any(feature = "authoring", test))]
use alloc::vec::Vec;

use crate::binary_io::{read_str32, read_u16};
#[cfg(any(feature = "typed-payload-encoding", test))]
use crate::binary_io::{write_str32, write_u16};
use serde::de::DeserializeOwned;
#[cfg(any(feature = "typed-payload-encoding", test))]
use serde::Serialize;

const MAGIC: [u8; 4] = *b"ATYP";
const FORMAT_VERSION: u16 = 1;

/// Encode a typed value into the `.acaciadata` payload envelope.
///
/// # Panics
///
/// Panics if the value's [`Serialize`] implementation rejects postcard
/// serialization.
#[cfg(any(feature = "typed-payload-encoding", test))]
pub fn encode<T: Serialize>(type_name: &str, value: &T) -> Vec<u8> {
    let payload = postcard::to_allocvec(value)
        .unwrap_or_else(|error| panic!("typed payload: postcard encode failed: {error}"));
    let mut buf = Vec::with_capacity(10 + type_name.len() + payload.len());
    buf.extend_from_slice(&MAGIC);
    write_u16(&mut buf, FORMAT_VERSION);
    write_str32(&mut buf, type_name);
    buf.extend_from_slice(&payload);
    buf
}

/// Decode a typed value previously produced by [`encode`].
///
/// Returns [`crate::BinaryError::Deserialize`] on a bad magic, an unsupported
/// version, a type-name mismatch, malformed postcard data, or trailing bytes.
pub fn decode<T: DeserializeOwned>(
    expected_type_name: &str,
    bytes: &[u8],
) -> Result<T, crate::BinaryError> {
    if bytes.len() < 4 || bytes[0..4] != MAGIC {
        return Err(crate::BinaryError::Deserialize(
            "typed payload: bad magic".to_string(),
        ));
    }
    let mut pos = 4;

    let version = read_u16(bytes, &mut pos)?;
    if version != FORMAT_VERSION {
        return Err(crate::BinaryError::Deserialize(format!(
            "typed payload: unsupported version: {version}"
        )));
    }

    let stored_type_name = read_str32(bytes, &mut pos)?;
    if stored_type_name != expected_type_name {
        return Err(crate::BinaryError::Deserialize(format!(
            "typed payload: type name mismatch: expected {expected_type_name:?}, found {stored_type_name:?}"
        )));
    }

    let (value, remaining) = postcard::take_from_bytes(&bytes[pos..]).map_err(|error| {
        crate::BinaryError::Deserialize(format!("typed payload: postcard decode failed: {error}"))
    })?;
    if !remaining.is_empty() {
        return Err(crate::BinaryError::Deserialize(format!(
            "typed payload: {} trailing byte(s) after complete payload",
            remaining.len()
        )));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Value;
    use alloc::string::String;
    use alloc::vec;
    use serde::Deserialize;

    const ASSET_TYPE: &str = "TestAsset";
    const FLOAT_SAMPLES_TYPE: &str = "FloatSamples";

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct TestAsset {
        weight: f32,
        index: u32,
        name: String,
        values: Vec<u32>,
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct FloatSamples {
        samples: Vec<f32>,
    }

    fn test_asset() -> TestAsset {
        TestAsset {
            weight: 1.25,
            index: 42,
            name: "typed asset".to_string(),
            values: vec![3, 5, 8, 13],
        }
    }

    fn float_samples(count: usize) -> FloatSamples {
        FloatSamples {
            samples: (0..count).map(|index| index as f32 * 0.25).collect(),
        }
    }

    #[test]
    fn round_trip_representative_struct() {
        let value = test_asset();
        let bytes = encode(ASSET_TYPE, &value);
        let decoded: TestAsset = decode(ASSET_TYPE, &bytes).expect("decode must succeed");
        assert_eq!(decoded, value);
    }

    #[test]
    fn round_trip_large_f32_vector_uses_four_bytes_per_sample() {
        const SAMPLE_COUNT: usize = 10_000;
        const EXTRA_SAMPLES: usize = 1_000;

        let value = float_samples(SAMPLE_COUNT);
        let bytes = encode(FLOAT_SAMPLES_TYPE, &value);
        let decoded: FloatSamples =
            decode(FLOAT_SAMPLES_TYPE, &bytes).expect("decode must succeed");
        assert_eq!(decoded, value);

        let larger_bytes = encode(
            FLOAT_SAMPLES_TYPE,
            &float_samples(SAMPLE_COUNT + EXTRA_SAMPLES),
        );
        assert_eq!(
            larger_bytes.len() - bytes.len(),
            EXTRA_SAMPLES * core::mem::size_of::<f32>()
        );
    }

    #[test]
    fn decode_rejects_bad_magic() {
        let mut bytes = encode(ASSET_TYPE, &test_asset());
        bytes[0] = b'X';
        let err = decode::<TestAsset>(ASSET_TYPE, &bytes).expect_err("bad magic must fail");
        assert_eq!(err.to_string(), "typed payload: bad magic");
    }

    #[test]
    fn decode_rejects_short_buffer() {
        let err = decode::<TestAsset>(ASSET_TYPE, b"AT").expect_err("short buffer must fail");
        assert_eq!(err.to_string(), "typed payload: bad magic");
    }

    #[test]
    fn decode_rejects_unsupported_version() {
        let mut bytes = encode(ASSET_TYPE, &test_asset());
        bytes[4..6].copy_from_slice(&2_u16.to_le_bytes());
        let err =
            decode::<TestAsset>(ASSET_TYPE, &bytes).expect_err("unsupported version must fail");
        assert_eq!(err.to_string(), "typed payload: unsupported version: 2");
    }

    #[test]
    fn decode_rejects_type_name_mismatch() {
        let bytes = encode(ASSET_TYPE, &test_asset());
        let err = decode::<TestAsset>("OtherAsset", &bytes).expect_err("wrong type name must fail");
        assert_eq!(
            err.to_string(),
            "typed payload: type name mismatch: expected \"OtherAsset\", found \"TestAsset\""
        );
    }

    #[test]
    fn decode_rejects_trailing_bytes() {
        let mut bytes = encode(ASSET_TYPE, &test_asset());
        bytes.push(0);
        let err = decode::<TestAsset>(ASSET_TYPE, &bytes).expect_err("trailing bytes must fail");
        assert_eq!(
            err.to_string(),
            "typed payload: 1 trailing byte(s) after complete payload"
        );
    }

    #[test]
    fn payload_forms_reject_each_others_magic() {
        let value_bytes = crate::binary_value::encode(&Value::Integer(42));
        let err = decode::<TestAsset>(ASSET_TYPE, &value_bytes)
            .expect_err("binary value bytes must fail typed decoding");
        assert_eq!(err.to_string(), "typed payload: bad magic");

        let typed_bytes = encode(ASSET_TYPE, &test_asset());
        let err = crate::binary_value::decode(&typed_bytes)
            .expect_err("typed payload bytes must fail binary value decoding");
        assert_eq!(err.to_string(), "binary value: bad magic");
    }
}
