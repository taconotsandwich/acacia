use core::fmt;
use core::str::FromStr;
use std::io::Read;
use std::path::Path;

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
#[path = "tests/hash/mod.rs"]
mod tests;
