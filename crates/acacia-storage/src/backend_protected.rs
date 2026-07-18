use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use std::str::FromStr;

use super::{PersistenceBackend, PersistenceError};

const MAGIC: &[u8; 4] = b"ACP1";
const FLAG_ENCRYPTED: u8 = 0x01;
const FLAG_HMAC: u8 = 0x02;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 32;

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PersistenceEncryption {
    None,
    Aes256Gcm,
}

impl PersistenceEncryption {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Aes256Gcm => "aes-256-gcm",
        }
    }
}

impl FromStr for PersistenceEncryption {
    type Err = PersistenceError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "none" => Ok(Self::None),
            "aes-256-gcm" => Ok(Self::Aes256Gcm),
            other => Err(PersistenceError::InvalidData(format!(
                "unknown persistence encryption '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PersistenceIntegrity {
    None,
    HmacSha256,
}

impl PersistenceIntegrity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::HmacSha256 => "hmac-sha256",
        }
    }
}

impl FromStr for PersistenceIntegrity {
    type Err = PersistenceError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "none" => Ok(Self::None),
            "hmac-sha256" => Ok(Self::HmacSha256),
            other => Err(PersistenceError::InvalidData(format!(
                "unknown persistence integrity '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone)]
pub struct PersistenceProtection {
    encryption: PersistenceEncryption,
    integrity: PersistenceIntegrity,
    key: [u8; 32],
}

impl PersistenceProtection {
    pub fn disabled() -> Self {
        Self {
            encryption: PersistenceEncryption::None,
            integrity: PersistenceIntegrity::None,
            key: [0; 32],
        }
    }

    pub fn new(
        encryption: PersistenceEncryption,
        integrity: PersistenceIntegrity,
        secret: impl AsRef<[u8]>,
    ) -> Result<Self, PersistenceError> {
        let secret = secret.as_ref();
        if (encryption != PersistenceEncryption::None || integrity != PersistenceIntegrity::None)
            && secret.is_empty()
        {
            return Err(PersistenceError::InvalidData(
                "persistence protection requires a non-empty secret".to_string(),
            ));
        }

        let mut hasher = Sha256::new();
        hasher.update(secret);
        let digest = hasher.finalize();
        let mut key = [0u8; 32];
        key.copy_from_slice(&digest);

        Ok(Self {
            encryption,
            integrity,
            key,
        })
    }

    pub fn from_env(
        encryption: PersistenceEncryption,
        integrity: PersistenceIntegrity,
        secret_key_env: Option<&str>,
    ) -> Result<Self, PersistenceError> {
        if encryption == PersistenceEncryption::None && integrity == PersistenceIntegrity::None {
            return Ok(Self::disabled());
        }

        let env_name = secret_key_env.ok_or_else(|| {
            PersistenceError::InvalidData(
                "persistence protection requires secret_key_env".to_string(),
            )
        })?;
        let secret = std::env::var(env_name).map_err(|_| {
            PersistenceError::InvalidData(format!(
                "persistence secret environment variable '{env_name}' is not set"
            ))
        })?;
        Self::new(encryption, integrity, secret)
    }

    pub fn is_enabled(&self) -> bool {
        self.encryption != PersistenceEncryption::None
            || self.integrity != PersistenceIntegrity::None
    }
}

pub struct ProtectedBackend<B> {
    inner: B,
    protection: PersistenceProtection,
}

impl<B> ProtectedBackend<B>
where
    B: PersistenceBackend,
{
    pub fn new(inner: B, protection: PersistenceProtection) -> Self {
        Self { inner, protection }
    }

    pub fn inner(&self) -> &B {
        &self.inner
    }
}

impl<B> PersistenceBackend for ProtectedBackend<B>
where
    B: PersistenceBackend,
{
    fn read(&self, key: &str) -> Result<Option<Vec<u8>>, PersistenceError> {
        let Some(bytes) = self.inner.read(key)? else {
            return Ok(None);
        };
        if !self.protection.is_enabled() {
            return Ok(Some(bytes));
        }
        Ok(Some(unprotect(&self.protection, &bytes)?))
    }

    fn write(&self, key: &str, data: &[u8]) -> Result<(), PersistenceError> {
        if self.protection.is_enabled() {
            self.inner.write(key, &protect(&self.protection, data)?)
        } else {
            self.inner.write(key, data)
        }
    }

    fn delete(&self, key: &str) -> Result<(), PersistenceError> {
        self.inner.delete(key)
    }

    fn list_keys(&self, prefix: &str) -> Result<Vec<String>, PersistenceError> {
        self.inner.list_keys(prefix)
    }
}

fn protect(
    protection: &PersistenceProtection,
    plaintext: &[u8],
) -> Result<Vec<u8>, PersistenceError> {
    let mut flags = 0u8;
    let mut nonce = [0u8; NONCE_LEN];
    let mut payload = plaintext.to_vec();

    if protection.encryption == PersistenceEncryption::Aes256Gcm {
        flags |= FLAG_ENCRYPTED;
        nonce.copy_from_slice(&uuid::Uuid::new_v4().as_bytes()[..NONCE_LEN]);
        let cipher = Aes256Gcm::new_from_slice(&protection.key)
            .map_err(|err| PersistenceError::InvalidData(err.to_string()))?;
        payload = cipher
            .encrypt(&Nonce::from(nonce), plaintext)
            .map_err(|err| PersistenceError::InvalidData(err.to_string()))?;
    }

    if protection.integrity == PersistenceIntegrity::HmacSha256 {
        flags |= FLAG_HMAC;
    }

    let mut encoded = Vec::with_capacity(MAGIC.len() + 1 + NONCE_LEN + 4 + payload.len() + TAG_LEN);
    encoded.extend_from_slice(MAGIC);
    encoded.push(flags);
    encoded.extend_from_slice(&nonce);
    encoded.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    encoded.extend_from_slice(&payload);

    if flags & FLAG_HMAC != 0 {
        let mut mac = <HmacSha256 as KeyInit>::new_from_slice(&protection.key)
            .map_err(|err| PersistenceError::InvalidData(err.to_string()))?;
        mac.update(&encoded);
        encoded.extend_from_slice(&mac.finalize().into_bytes());
    }

    Ok(encoded)
}

fn unprotect(
    protection: &PersistenceProtection,
    encoded: &[u8],
) -> Result<Vec<u8>, PersistenceError> {
    if encoded.len() < MAGIC.len() + 1 + NONCE_LEN + 4 || &encoded[..4] != MAGIC {
        return Err(PersistenceError::InvalidData(
            "protected persistence payload has invalid header".to_string(),
        ));
    }

    let flags = encoded[4];
    let nonce = &encoded[5..5 + NONCE_LEN];
    let payload_len_offset = 5 + NONCE_LEN;
    let payload_len = u32::from_le_bytes(
        encoded[payload_len_offset..payload_len_offset + 4]
            .try_into()
            .unwrap(),
    ) as usize;
    let payload_offset = payload_len_offset + 4;
    let tag_len = if flags & FLAG_HMAC != 0 { TAG_LEN } else { 0 };
    let expected_len = payload_offset
        .checked_add(payload_len)
        .and_then(|len| len.checked_add(tag_len))
        .ok_or_else(|| {
            PersistenceError::InvalidData("protected payload is too large".to_string())
        })?;
    if expected_len != encoded.len() {
        return Err(PersistenceError::InvalidData(
            "protected persistence payload length mismatch".to_string(),
        ));
    }

    if flags & FLAG_HMAC != 0 {
        if protection.integrity != PersistenceIntegrity::HmacSha256 {
            return Err(PersistenceError::InvalidData(
                "protected persistence payload requires HMAC integrity".to_string(),
            ));
        }
        let tag_offset = payload_offset + payload_len;
        let mut mac = <HmacSha256 as KeyInit>::new_from_slice(&protection.key)
            .map_err(|err| PersistenceError::InvalidData(err.to_string()))?;
        mac.update(&encoded[..tag_offset]);
        mac.verify_slice(&encoded[tag_offset..])
            .map_err(|_| PersistenceError::InvalidData("persistence HMAC mismatch".to_string()))?;
    }

    let payload = &encoded[payload_offset..payload_offset + payload_len];
    if flags & FLAG_ENCRYPTED != 0 {
        if protection.encryption != PersistenceEncryption::Aes256Gcm {
            return Err(PersistenceError::InvalidData(
                "protected persistence payload requires AES-256-GCM".to_string(),
            ));
        }
        let cipher = Aes256Gcm::new_from_slice(&protection.key)
            .map_err(|err| PersistenceError::InvalidData(err.to_string()))?;
        let nonce = Nonce::try_from(nonce).map_err(|_| {
            PersistenceError::InvalidData("persistence nonce length invalid".to_string())
        })?;
        cipher
            .decrypt(&nonce, payload)
            .map_err(|_| PersistenceError::InvalidData("persistence decrypt failed".to_string()))
    } else {
        Ok(payload.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    #[derive(Default)]
    struct MemoryBackend {
        data: Mutex<BTreeMap<String, Vec<u8>>>,
    }

    impl PersistenceBackend for MemoryBackend {
        fn read(&self, key: &str) -> Result<Option<Vec<u8>>, PersistenceError> {
            Ok(self.data.lock().unwrap().get(key).cloned())
        }

        fn write(&self, key: &str, data: &[u8]) -> Result<(), PersistenceError> {
            self.data
                .lock()
                .unwrap()
                .insert(key.to_string(), data.to_vec());
            Ok(())
        }

        fn delete(&self, key: &str) -> Result<(), PersistenceError> {
            self.data.lock().unwrap().remove(key);
            Ok(())
        }

        fn list_keys(&self, prefix: &str) -> Result<Vec<String>, PersistenceError> {
            Ok(self
                .data
                .lock()
                .unwrap()
                .keys()
                .filter(|key| key.starts_with(prefix))
                .cloned()
                .collect())
        }
    }

    #[test]
    fn protected_backend_round_trips_encrypted_payload() {
        let protection = PersistenceProtection::new(
            PersistenceEncryption::Aes256Gcm,
            PersistenceIntegrity::HmacSha256,
            b"secret",
        )
        .unwrap();
        let backend = ProtectedBackend::new(MemoryBackend::default(), protection);

        backend.write("options.toml", b"plain").unwrap();
        let stored = backend.inner().data.lock().unwrap()["options.toml"].clone();
        assert_ne!(stored, b"plain");
        assert_eq!(
            backend.read("options.toml").unwrap(),
            Some(b"plain".to_vec())
        );
    }

    #[test]
    fn protected_backend_rejects_tampered_payload() {
        let protection = PersistenceProtection::new(
            PersistenceEncryption::None,
            PersistenceIntegrity::HmacSha256,
            b"secret",
        )
        .unwrap();
        let backend = ProtectedBackend::new(MemoryBackend::default(), protection);

        backend.write("options.toml", b"plain").unwrap();
        backend
            .inner()
            .data
            .lock()
            .unwrap()
            .get_mut("options.toml")
            .unwrap()[10] ^= 0xFF;

        let err = backend.read("options.toml").unwrap_err();
        assert!(matches!(err, PersistenceError::InvalidData(_)));
    }

    #[test]
    fn protection_config_accepts_only_v1_tokens() {
        assert_eq!(
            "aes-256-gcm".parse::<PersistenceEncryption>().unwrap(),
            PersistenceEncryption::Aes256Gcm
        );
        assert_eq!(
            "hmac-sha256".parse::<PersistenceIntegrity>().unwrap(),
            PersistenceIntegrity::HmacSha256
        );
        assert_eq!(PersistenceEncryption::Aes256Gcm.as_str(), "aes-256-gcm");
        assert_eq!(PersistenceIntegrity::HmacSha256.as_str(), "hmac-sha256");
        for value in ["", "disabled", "aes_256_gcm", "aes256gcm", "aes-gcm"] {
            assert!(value.parse::<PersistenceEncryption>().is_err(), "{value}");
        }
        for value in ["", "disabled", "hmac_sha256", "hmacsha256", "sha256-hmac"] {
            assert!(value.parse::<PersistenceIntegrity>().is_err(), "{value}");
        }
    }
}
