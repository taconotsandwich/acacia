//! Rust scripts on the store the managed `SaveSystem` and options write: the local
//! persistence seam over a real `PersistenceManager`, read against the slot and
//! options files the C# suite and `acacia-storage` author under
//! `testdata/serialization/`.

#![forbid(unsafe_code)]

#[path = "../tree_interop/golden.rs"]
mod golden;
mod scripts;
mod seam;

use std::path::Path;

use acacia_ecs::World;
use acacia_storage::PersistenceManager;
use tempfile::TempDir;

/// A world holding a filesystem store with `max_slots` save slots, and the
/// directory the store writes into.
pub struct Store {
    pub dir: TempDir,
    pub world: World,
}

impl Store {
    pub fn new(max_slots: u32) -> Self {
        let dir = tempfile::tempdir().expect("temporary store directory");
        let mut world = World::new();
        world.insert_resource(PersistenceManager::filesystem(dir.path(), max_slots));
        Self { dir, world }
    }

    /// The store the world holds, for checking what a seam call left in it.
    pub fn manager(&self) -> PersistenceManager {
        (*self.world.resource::<PersistenceManager>()).clone()
    }

    /// Put `bytes` at the store key `key`, as another writer of the same store would.
    pub fn place(&self, key: &str, bytes: &[u8]) {
        let path = self.dir.path().join(key);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("key directory");
        std::fs::write(path, bytes).expect("placed file");
    }
}

/// The bytes of a fixture under `testdata/serialization/`.
pub fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/serialization")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}
