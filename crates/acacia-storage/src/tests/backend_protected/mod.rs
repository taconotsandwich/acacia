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

    backend.write("options.bin", b"plain").unwrap();
    let stored = backend.inner().data.lock().unwrap()["options.bin"].clone();
    assert_ne!(stored, b"plain");
    assert_eq!(
        backend.read("options.bin").unwrap(),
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

    backend.write("options.bin", b"plain").unwrap();
    backend
        .inner()
        .data
        .lock()
        .unwrap()
        .get_mut("options.bin")
        .unwrap()[10] ^= 0xFF;

    let err = backend.read("options.bin").unwrap_err();
    assert!(matches!(err, PersistenceError::InvalidData(_)));
}

#[test]
fn protection_config_accepts_only_current_tokens() {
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
