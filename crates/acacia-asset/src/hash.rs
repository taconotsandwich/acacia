use std::io::Read;
use std::path::Path;

use sha2::{Digest, Sha256};

pub fn hash_bytes(data: &[u8]) -> String {
    encode_digest(Sha256::digest(data))
}

pub fn hash_file(path: &Path) -> Result<String, std::io::Error> {
    let file = std::fs::File::open(path)?;
    hash_reader(file)
}

pub(crate) fn hash_reader(mut reader: impl Read) -> Result<String, std::io::Error> {
    let mut hasher = Sha256::new();
    let mut chunk = [0u8; 65536];
    loop {
        let n = reader.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        hasher.update(&chunk[..n]);
    }
    Ok(encode_digest(hasher.finalize()))
}

fn encode_digest(digest: impl AsRef<[u8]>) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";

    let bytes = digest.as_ref();
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        encoded.push(HEX[(byte >> 4) as usize] as char);
        encoded.push(HEX[(byte & 0x0f) as usize] as char);
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn hash_bytes_known_vector_empty() {
        let h = hash_bytes(b"");
        assert_eq!(
            h,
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
        assert_eq!(h.len(), 64);
        assert!(h.chars().all(|c| c.is_ascii_hexdigit()));
    }
}
