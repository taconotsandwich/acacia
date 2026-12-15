use std::any::TypeId;
use std::sync::{Mutex, OnceLock};

struct Entry {
    owner: TypeId,
    types: &'static [&'static str],
}

static REGISTERED_ASSET_TYPES: OnceLock<Mutex<Vec<Entry>>> = OnceLock::new();

fn entries() -> &'static Mutex<Vec<Entry>> {
    REGISTERED_ASSET_TYPES.get_or_init(|| Mutex::new(Vec::new()))
}

/// Register the catalog asset type names a package exposes to managed scripts.
///
/// Registrations are keyed by `Owner`'s `TypeId`; a second registration by the
/// same owner does nothing.
pub fn register<Owner: 'static>(types: &'static [&'static str]) {
    let owner = TypeId::of::<Owner>();
    let mut guard = entries().lock().unwrap_or_else(|poison| poison.into_inner());
    if guard.iter().any(|entry| entry.owner == owner) {
        return;
    }
    guard.push(Entry { owner, types });
}

/// Whether any registered package exposes `requested_type`.
pub fn is_known(requested_type: &str) -> bool {
    let guard = entries().lock().unwrap_or_else(|poison| poison.into_inner());
    guard.iter().any(|entry| entry.types.contains(&requested_type))
}
