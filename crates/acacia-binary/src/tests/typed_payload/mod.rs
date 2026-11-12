use super::*;
use crate::Value;
use alloc::string::String;
use alloc::vec;
use serde::Deserialize;

mod golden;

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
    let bytes = encode(ASSET_TYPE, &value).unwrap();
    let decoded: TestAsset = decode(ASSET_TYPE, &bytes).expect("decode must succeed");
    assert_eq!(decoded, value);
}

#[test]
fn round_trip_large_f32_vector_uses_four_bytes_per_sample() {
    const SAMPLE_COUNT: usize = 10_000;
    const EXTRA_SAMPLES: usize = 1_000;

    let value = float_samples(SAMPLE_COUNT);
    let bytes = encode(FLOAT_SAMPLES_TYPE, &value).unwrap();
    let decoded: FloatSamples = decode(FLOAT_SAMPLES_TYPE, &bytes).expect("decode must succeed");
    assert_eq!(decoded, value);

    let larger_bytes = encode(
        FLOAT_SAMPLES_TYPE,
        &float_samples(SAMPLE_COUNT + EXTRA_SAMPLES),
    )
    .unwrap();
    assert_eq!(
        larger_bytes.len() - bytes.len(),
        EXTRA_SAMPLES * core::mem::size_of::<f32>()
    );
}

#[test]
fn decode_rejects_bad_magic() {
    let mut bytes = encode(ASSET_TYPE, &test_asset()).unwrap();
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
    let mut bytes = encode(ASSET_TYPE, &test_asset()).unwrap();
    bytes[4..6].copy_from_slice(&u16::MAX.to_le_bytes());
    let err = decode::<TestAsset>(ASSET_TYPE, &bytes).expect_err("unsupported version must fail");
    assert_eq!(
        err.to_string(),
        format!(
            "typed payload: unsupported version {}; expected 1",
            u16::MAX
        )
    );
}

#[test]
fn decode_rejects_type_name_mismatch() {
    let bytes = encode(ASSET_TYPE, &test_asset()).unwrap();
    let err = decode::<TestAsset>("OtherAsset", &bytes).expect_err("wrong type name must fail");
    assert_eq!(
        err.to_string(),
        "typed payload: type name mismatch: expected \"OtherAsset\", found \"TestAsset\""
    );
}

#[test]
fn decode_rejects_trailing_bytes() {
    let mut bytes = encode(ASSET_TYPE, &test_asset()).unwrap();
    bytes.push(0);
    let err = decode::<TestAsset>(ASSET_TYPE, &bytes).expect_err("trailing bytes must fail");
    assert_eq!(
        err.to_string(),
        "typed payload: 1 trailing byte(s) after complete payload"
    );
}

#[test]
fn payload_forms_reject_each_others_magic() {
    let value_bytes = crate::binary_value::encode(&Value::Integer(42)).unwrap();
    let err = decode::<TestAsset>(ASSET_TYPE, &value_bytes)
        .expect_err("binary value bytes must fail typed decoding");
    assert_eq!(err.to_string(), "typed payload: bad magic");

    let typed_bytes = encode(ASSET_TYPE, &test_asset()).unwrap();
    let err = crate::binary_value::decode(&typed_bytes)
        .expect_err("typed payload bytes must fail binary value decoding");
    assert_eq!(err.to_string(), "binary value: bad magic");
}

/// A value whose `Serialize` implementation always fails.
struct Unserializable;

impl Serialize for Unserializable {
    fn serialize<S: serde::Serializer>(&self, _serializer: S) -> Result<S::Ok, S::Error> {
        Err(serde::ser::Error::custom("refused"))
    }
}

#[test]
fn encode_returns_the_serializer_error_instead_of_panicking() {
    let err = encode(ASSET_TYPE, &Unserializable).expect_err("a failing value must not encode");
    assert!(matches!(err, crate::BinaryError::Serialize(_)));
    assert_eq!(
        err.to_string(),
        "typed payload: postcard encode failed: Serde Serialization Error"
    );
}
