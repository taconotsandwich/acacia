use super::*;
use std::collections::BTreeMap;
use std::sync::Mutex;

#[derive(Default)]
struct MemoryConsoleProvider {
    data: Mutex<BTreeMap<String, Vec<u8>>>,
}

impl ConsolePersistenceProvider for MemoryConsoleProvider {
    fn read_save_bytes(&self, key: &str) -> Result<Option<Vec<u8>>, PersistenceError> {
        Ok(self.data.lock().unwrap().get(key).cloned())
    }

    fn write_save_bytes(&self, key: &str, data: &[u8]) -> Result<(), PersistenceError> {
        self.data
            .lock()
            .unwrap()
            .insert(key.to_string(), data.to_vec());
        Ok(())
    }

    fn delete_save_bytes(&self, key: &str) -> Result<(), PersistenceError> {
        self.data.lock().unwrap().remove(key);
        Ok(())
    }

    fn list_save_keys(&self, prefix: &str) -> Result<Vec<String>, PersistenceError> {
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
fn console_backend_delegates_storage_operations() {
    let backend = ConsoleSdkBackend::new(MemoryConsoleProvider::default());

    backend.write("saves/slot_0.bin", b"data").unwrap();
    assert_eq!(
        backend.read("saves/slot_0.bin").unwrap(),
        Some(b"data".to_vec())
    );
    assert_eq!(
        backend.list_keys("saves/").unwrap(),
        vec!["saves/slot_0.bin"]
    );

    backend.delete("saves/slot_0.bin").unwrap();
    assert_eq!(backend.read("saves/slot_0.bin").unwrap(), None);
}

#[test]
fn console_backend_rejects_invalid_keys() {
    let backend = ConsoleSdkBackend::new(MemoryConsoleProvider::default());
    let err = backend.write("../slot.bin", b"bad").unwrap_err();
    assert!(matches!(err, PersistenceError::InvalidKey(_)));
}
