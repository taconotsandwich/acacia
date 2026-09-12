use super::*;
use std::io::Write;

#[test]
fn hash_bytes_known_vector_empty() {
    let h = hash_bytes(b"");
    assert_eq!(
        h.as_str(),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

#[test]
fn hash_bytes_consistency() {
    let input = b"hello world";
    assert_eq!(hash_bytes(input), hash_bytes(input));
}

#[test]
fn hash_bytes_different_inputs_differ() {
    let a = hash_bytes(b"foo");
    let b = hash_bytes(b"bar");
    assert_ne!(a, b);
}

#[test]
fn hash_file_matches_hash_bytes() {
    let content = b"test file content for hashing";
    let mut path = std::env::temp_dir();
    path.push("acacia_asset_hash_test.bin");
    {
        let mut f = std::fs::File::create(&path).expect("create temp file");
        f.write_all(content).expect("write content");
    }
    let file_hash = hash_file(&path).expect("hash file");
    let bytes_hash = hash_bytes(content);
    std::fs::remove_file(&path).ok();
    assert_eq!(file_hash, bytes_hash);
}

#[test]
fn hash_is_64_hex_chars() {
    let h = hash_bytes(b"test");
    assert_eq!(h.as_str().len(), 64);
    assert!(h.as_str().chars().all(|c| c.is_ascii_hexdigit()));
}

#[test]
fn digest_rejects_noncanonical_text() {
    let canonical = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
    assert_eq!(Sha256Digest::parse(canonical).unwrap().as_str(), canonical);
    assert!(Sha256Digest::parse(&canonical.to_uppercase()).is_err());
    assert!(Sha256Digest::parse(&canonical[..63]).is_err());
    assert!(Sha256Digest::parse(&format!("{}g", &canonical[..63])).is_err());
}

#[test]
fn digest_serde_is_canonical_hex() {
    let digest = hash_bytes(b"test");
    let encoded = serde_json::to_string(&digest).unwrap();
    assert_eq!(
        encoded,
        "\"9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08\""
    );
    assert_eq!(
        serde_json::from_str::<Sha256Digest>(&encoded).unwrap(),
        digest
    );
    for invalid in [
        digest.as_str().to_uppercase(),
        digest.as_str()[..63].to_owned(),
        format!("{}0", digest.as_str()),
        format!("{}g", &digest.as_str()[..63]),
        format!(" {}", digest.as_str()),
        format!("{}\n", digest.as_str()),
        "é".repeat(32),
        String::new(),
    ] {
        let error = serde_json::from_value::<Sha256Digest>(serde_json::json!(invalid)).unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("SHA-256 digest '{invalid}' is not canonical lowercase hexadecimal")
        );
    }
}

#[test]
fn digest_serde_rejects_nonstring_json() {
    for (value, unexpected) in [
        (serde_json::json!(null), "null"),
        (serde_json::json!(true), "boolean `true`"),
        (serde_json::json!(123), "integer `123`"),
        (serde_json::json!(1.5), "floating point `1.5`"),
        (serde_json::json!({}), "map"),
        (serde_json::json!([]), "sequence"),
        (
            serde_json::json!(hash_bytes(b"test").as_str().as_bytes()),
            "sequence",
        ),
    ] {
        let error = serde_json::from_value::<Sha256Digest>(value).unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("invalid type: {unexpected}, expected a string")
        );
    }
}

#[test]
fn digest_serde_preserves_string_byte_validation() {
    use serde::de::value::{BorrowedBytesDeserializer, BytesDeserializer, Error};

    let digest = hash_bytes(b"test");
    assert_eq!(
        Sha256Digest::deserialize(BytesDeserializer::<Error>::new(digest.as_str().as_bytes()))
            .unwrap(),
        digest
    );
    assert_eq!(
        Sha256Digest::deserialize(BorrowedBytesDeserializer::<Error>::new(
            digest.as_str().as_bytes()
        ))
        .unwrap(),
        digest
    );

    let uppercase = digest.as_str().to_uppercase();
    let error = Sha256Digest::deserialize(BytesDeserializer::<Error>::new(uppercase.as_bytes()))
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        format!("SHA-256 digest '{uppercase}' is not canonical lowercase hexadecimal")
    );

    let error =
        Sha256Digest::deserialize(BytesDeserializer::<Error>::new(&[0xff; 64])).unwrap_err();
    assert_eq!(
        error.to_string(),
        "invalid value: byte array, expected a string"
    );
}
