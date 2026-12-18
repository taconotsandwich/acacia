//! Native half of the managed persistence tests: a world whose store keeps its
//! keys in memory. Built only with `test-fixtures`, which
//! `.config/just/managed-native-ffi` turns on through `acacia-runtime`, so no
//! shipped runtime exports it.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use acacia_core::PersistenceError;
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::world_ptr::{install_owned_world, uninstall_owned_world};
use acacia_storage::{PersistenceBackend, SaveSystem};

use super::{reset_administrative_state, save_system, set_store};

/// The slot limit of the fixture store.
const FIXTURE_SLOTS: u32 = 4;

/// How long [`acacia_test_persistence_flush`] waits for the store's worker.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(20);

/// Keys in memory. One that refuses writes fails every write and delete.
struct FixtureBackend {
    keys: Mutex<BTreeMap<String, Vec<u8>>>,
    refuse_writes: bool,
}

impl FixtureBackend {
    fn stored(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Vec<u8>>> {
        self.keys.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn check_writable(&self) -> Result<(), PersistenceError> {
        if self.refuse_writes {
            return Err(PersistenceError::IO("the fixture backend refuses writes".to_owned()));
        }
        Ok(())
    }
}

impl PersistenceBackend for FixtureBackend {
    fn read(&self, key: &str) -> Result<Option<Vec<u8>>, PersistenceError> {
        Ok(self.stored().get(key).cloned())
    }

    fn write(&self, key: &str, data: &[u8]) -> Result<(), PersistenceError> {
        self.check_writable()?;
        self.stored().insert(key.to_owned(), data.to_vec());
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<(), PersistenceError> {
        self.check_writable()?;
        self.stored().remove(key);
        Ok(())
    }

    fn list_keys(&self, prefix: &str) -> Result<Vec<String>, PersistenceError> {
        Ok(self
            .stored()
            .keys()
            .filter(|key| key.starts_with(prefix))
            .cloned()
            .collect())
    }
}

/// Pin a world on this thread whose `SaveSystem` and `Options` keep their keys
/// in memory and refuse every write and delete when `refuse_writes` is
/// non-zero, and set its store for threads with no world bound, as the
/// runtime's install does. Returns the handle
/// [`acacia_test_persistence_world_uninstall`] takes, or 0 when a world is
/// already pinned.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_persistence_world_install(refuse_writes: u8) -> u64 {
    acacia_ffi_abi::guard(|| {
        let backend = FixtureBackend {
            keys: Mutex::default(),
            refuse_writes: refuse_writes != 0,
        };
        let save_system = SaveSystem::new(backend, FIXTURE_SLOTS);
        let mut world = Box::new(World::new());
        world.insert_resource(save_system.options());
        world.insert_resource(save_system.clone());
        match install_owned_world(world) {
            Some(handle) => {
                set_store(Some(save_system));
                handle
            }
            None => {
                set_last_error("script world pointer already set");
                0
            }
        }
    })
}

/// Wait until every operation the store this thread reaches started has
/// finished. Returns 1 once they have, or 0 with the error in the last-error
/// buffer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_persistence_flush() -> u8 {
    acacia_ffi_abi::guard(|| {
        let Ok(save_system) = save_system() else {
            return 0;
        };
        match save_system.flush(FLUSH_TIMEOUT) {
            Ok(()) => 1,
            Err(error) => {
                set_last_error(&error.to_string());
                0
            }
        }
    })
}

/// Unpin and free the world [`acacia_test_persistence_world_install`]
/// returned `handle` for and clear the store it set, as the runtime's
/// shutdown does, then drop every save operation handle, as leaving Play
/// does. Returns 0, and frees nothing, for any other handle.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_persistence_world_uninstall(handle: u64) -> u8 {
    acacia_ffi_abi::guard(|| {
        if !uninstall_owned_world(handle) {
            return 0;
        }
        set_store(None);
        match reset_administrative_state() {
            Ok(()) => 1,
            Err(error) => {
                set_last_error(&error.to_string());
                0
            }
        }
    })
}
