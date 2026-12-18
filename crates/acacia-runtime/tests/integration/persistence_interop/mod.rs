//! Rust scripts on the store the managed `SaveSystem` and options write: the
//! registered persistence seam over real `SaveSystem`, `Options`, and
//! `PersistenceRegistry` resources, read against the slot and options files
//! under `testdata/serialization/`; and the installed store the C ABI reaches
//! from a thread with no world bound.

mod golden;
mod runtime_store;
mod scripts;
mod seam;

use std::path::Path;
use std::time::Duration;

use acacia_core::{PersistenceError, SaveTask};
use acacia_ecs::World;
use acacia_storage::{Options, SaveSystem};
use tempfile::TempDir;

/// A world holding a filesystem store with `max_slots` save slots, and the
/// directory the store writes into.
pub struct Store {
    pub dir: TempDir,
    pub world: World,
}

impl Store {
    pub fn new(max_slots: u32) -> Self {
        Self::holding(max_slots, &[])
    }

    /// A store over a directory that holds `files`, each a store key and its
    /// bytes, before the store is built: it reads its options document once,
    /// when it is built.
    pub fn holding(max_slots: u32, files: &[(&str, &[u8])]) -> Self {
        let dir = tempfile::tempdir().expect("temporary store directory");
        for (key, bytes) in files {
            place(dir.path(), key, bytes);
        }
        let mut world = World::new();
        let save_system = SaveSystem::filesystem(dir.path(), max_slots);
        let options = save_system.options();
        let registry = save_system.persistence_registry();
        world.insert_resource(save_system);
        world.insert_resource(options);
        world.insert_resource(registry);
        Self { dir, world }
    }

    /// The store the world holds, for checking what a seam call left in it.
    pub fn save_system(&self) -> SaveSystem {
        (*self.world.resource::<SaveSystem>()).clone()
    }

    /// The options store the world holds, for checking what a seam call left in it.
    pub fn options(&self) -> Options {
        (*self.world.resource::<Options>()).clone()
    }

    /// Wait until the store has finished every operation started so far,
    /// then take `task`'s result. The time limit only stops an operation
    /// that never finishes.
    pub fn finish<T: Send + 'static>(&self, task: SaveTask<T>) -> Result<T, PersistenceError> {
        self.save_system()
            .flush(Duration::from_secs(10))
            .expect("the store finishes its operations");
        match task.try_take() {
            Ok(result) => result,
            Err(_) => panic!("a flushed operation has finished"),
        }
    }

    /// The options the store's directory holds once every write started so
    /// far has finished, read by a store built over it afresh.
    pub fn options_on_disk(&self) -> Options {
        self.save_system()
            .flush(Duration::from_secs(10))
            .expect("the store finishes its operations");
        SaveSystem::filesystem(self.dir.path(), 1).options()
    }

    /// Put `bytes` at the store key `key`, as another writer of the same store would.
    pub fn place(&self, key: &str, bytes: &[u8]) {
        place(self.dir.path(), key, bytes);
    }
}

fn place(dir: &Path, key: &str, bytes: &[u8]) {
    let path = dir.join(key);
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("key directory");
    std::fs::write(path, bytes).expect("placed file");
}

/// The bytes of a C#-written fixture under `testdata/serialization/`.
pub fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/serialization")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}
