use std::fmt;
use std::io::Read;
use std::path::Path;
use std::str::FromStr;

use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Sha256Digest(String);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("SHA-256 digest '{value}' is not canonical lowercase hexadecimal")]
pub struct Sha256DigestParseError {
    value: String,
}

impl Sha256Digest {
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(encode_bytes(&bytes))
    }

    pub fn parse(value: &str) -> Result<Self, Sha256DigestParseError> {
        Self::try_from(value)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Sha256Digest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl AsRef<str> for Sha256Digest {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl FromStr for Sha256Digest {
    type Err = Sha256DigestParseError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::try_from(value)
    }
}

impl TryFrom<&str> for Sha256Digest {
    type Error = Sha256DigestParseError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        if value.len() == 64
            && value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            Ok(Self(value.to_owned()))
        } else {
            Err(Sha256DigestParseError {
                value: value.to_owned(),
            })
        }
    }
}

impl TryFrom<String> for Sha256Digest {
    type Error = Sha256DigestParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.len() == 64
            && value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            Ok(Self(value))
        } else {
            Err(Sha256DigestParseError { value })
        }
    }
}

impl Serialize for Sha256Digest {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Sha256Digest {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::try_from(value).map_err(de::Error::custom)
    }
}

pub fn hash_bytes(data: &[u8]) -> Sha256Digest {
    encode_digest(Sha256::digest(data))
}

pub fn hash_file(path: &Path) -> Result<Sha256Digest, std::io::Error> {
    let file = std::fs::File::open(path)?;
    hash_reader(file)
}

pub(crate) fn hash_reader(mut reader: impl Read) -> Result<Sha256Digest, std::io::Error> {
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

fn encode_digest(digest: impl AsRef<[u8]>) -> Sha256Digest {
    let bytes: [u8; 32] = digest
        .as_ref()
        .try_into()
        .expect("SHA-256 always produces 32 bytes");
    Sha256Digest::from_bytes(bytes)
}

fn encode_bytes(bytes: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";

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
}
