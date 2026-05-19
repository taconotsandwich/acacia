use std::io::Read;
use std::path::Path;

pub fn hash_bytes(data: &[u8]) -> String {
    format!("{:016x}", xxhash_rust::xxh3::xxh3_64(data))
}

pub fn hash_file(path: &Path) -> Result<String, std::io::Error> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = xxhash_rust::xxh3::Xxh3::new();
    let mut chunk = [0u8; 65536];
    loop {
        let n = file.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        hasher.update(&chunk[..n]);
    }
    Ok(format!("{:016x}", hasher.digest()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn hash_bytes_known_vector_empty() {
        let h = hash_bytes(b"");
        assert_eq!(h, format!("{:016x}", xxhash_rust::xxh3::xxh3_64(b"")));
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
    fn hash_is_16_hex_chars() {
        let h = hash_bytes(b"test");
        assert_eq!(h.len(), 16);
        assert!(h.chars().all(|c| c.is_ascii_hexdigit()));
    }
}
