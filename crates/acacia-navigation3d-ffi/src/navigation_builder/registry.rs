use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use acacia_navigation_core::bake::NavMeshBuilder3D;

/// Process-global registry of active builders, keyed by non-zero `u64`
/// handle.
struct BuilderRegistry {
    next_id: u64,
    entries: HashMap<u64, NavMeshBuilder3D>,
}

impl BuilderRegistry {
    fn new() -> Self {
        Self {
            next_id: 1,
            entries: HashMap::new(),
        }
    }
}

fn builder_registry() -> &'static Mutex<BuilderRegistry> {
    static REG: OnceLock<Mutex<BuilderRegistry>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(BuilderRegistry::new()))
}

fn lock_registry() -> std::sync::MutexGuard<'static, BuilderRegistry> {
    match builder_registry().lock() {
        Ok(g) => g,
        Err(poison) => poison.into_inner(),
    }
}

pub(super) fn insert_new_builder() -> u64 {
    let mut reg = lock_registry();
    let id = reg.next_id;
    reg.next_id = reg.next_id.checked_add(1).unwrap_or(1);
    reg.entries.insert(id, NavMeshBuilder3D::new());
    id
}

pub(super) fn remove_builder(handle: u64) -> bool {
    let mut reg = lock_registry();
    reg.entries.remove(&handle).is_some()
}

pub(super) fn replace_with_new_builder(handle: u64) -> bool {
    with_builder_mut(handle, |entry| {
        *entry = NavMeshBuilder3D::new();
    })
    .is_some()
}

pub(super) fn with_builder_mut<R>(
    handle: u64,
    f: impl FnOnce(&mut NavMeshBuilder3D) -> R,
) -> Option<R> {
    let mut reg = lock_registry();
    let entry = reg.entries.get_mut(&handle)?;
    Some(f(entry))
}

pub(super) fn clone_builder(handle: u64) -> Option<NavMeshBuilder3D> {
    let reg = lock_registry();
    reg.entries.get(&handle).cloned()
}
