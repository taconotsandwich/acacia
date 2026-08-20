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
    assert!(serde_json::from_str::<Sha256Digest>(
        "\"9F86D081884C7D659A2FEAA0C55AD015A3BF4F1B2B0B822CD15D6C15B0F00A08\""
    )
    .is_err());
}
