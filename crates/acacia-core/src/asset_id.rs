use alloc::format;
use alloc::string::ToString;
use core::any::TypeId;
use core::fmt;
use core::marker::PhantomData;
use core::str::FromStr;
use core::sync::atomic::{AtomicUsize, Ordering};

#[cfg(not(feature = "std"))]
use crate::__private::{
    collections::HashMap,
    sync::{Mutex, Once},
};
#[cfg(feature = "std")]
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// AssetIdParseError
// ---------------------------------------------------------------------------

#[derive(Debug, thiserror::Error)]
pub enum AssetIdParseError {
    #[error("invalid asset id: {0}")]
    InvalidUuid(#[from] uuid::Error),
}

// ---------------------------------------------------------------------------
// AssetId
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AssetId(Uuid);

impl AssetId {
    pub const NIL: AssetId = AssetId(Uuid::nil());

    pub fn new() -> AssetId {
        AssetId(crate::__private::fresh_uuid())
    }

    pub const fn from_uuid(uuid: Uuid) -> AssetId {
        AssetId(uuid)
    }

    pub const fn from_bytes(bytes: [u8; 16]) -> AssetId {
        AssetId(Uuid::from_bytes(bytes))
    }

    pub const fn as_bytes(&self) -> &[u8; 16] {
        self.0.as_bytes()
    }

    pub fn value(&self) -> Uuid {
        self.0
    }

    /// Derive a deterministic child asset id from a `parent` id and a string
    /// `fragment` (e.g. `"lod/0"`).
    ///
    /// The same `(parent, fragment)` pair always yields the same id, and
    /// different fragments yield different ids. This is the single source of
    /// truth for subasset id derivation: the import pipeline uses it to emit
    /// per-fragment subassets, and runtime systems use it to reconstruct those
    /// ids without an import context. The derivation (UUID v5 over
    /// `acacia://asset/{parent}#{fragment}`) must stay byte-for-byte stable, or
    /// previously imported subassets would no longer resolve.
    pub fn subasset(parent: AssetId, fragment: &str) -> AssetId {
        let name = format!("acacia://asset/{parent}#{fragment}");
        AssetId(Uuid::new_v5(&Uuid::NAMESPACE_URL, name.as_bytes()))
    }

    /// Derive a deterministic asset id from a stable string name (e.g. a project
    /// settings key like `"settings://render_pipeline"`).
    ///
    /// This MUST stay byte-for-byte identical to the managed `AssetId.FromStableName`
    /// in `dotnet/Acacia/Engine/Asset.cs`: SHA-256 the UTF-8 name, take the first 16
    /// bytes, force the UUID version nibble to 5 and the RFC 4122 variant, and treat
    /// the result as RFC 4122 big-endian bytes. The runtime uses this to cache staged
    /// `settings/project/*.acaciadata` into the C# `DataBridge` under the same id the
    /// managed `ProjectSettings.Get<T>()` looks up, so settings authored on disk reach
    /// managed consumers (the additive renderer merge depends on it).
    pub fn from_stable_name(name: &str) -> AssetId {
        use sha2::{Digest, Sha256};
        let digest = Sha256::digest(name.as_bytes());
        let mut bytes = [0u8; 16];
        bytes.copy_from_slice(&digest[..16]);
        bytes[6] = (bytes[6] & 0x0F) | 0x50;
        bytes[8] = (bytes[8] & 0x3F) | 0x80;
        AssetId(Uuid::from_bytes(bytes))
    }
}

impl Default for AssetId {
    fn default() -> AssetId {
        AssetId::new()
    }
}

impl fmt::Debug for AssetId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let full = self.0.simple().to_string();
        write!(f, "AssetId({})", &full[..8])
    }
}

impl fmt::Display for AssetId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl FromStr for AssetId {
    type Err = AssetIdParseError;

    fn from_str(s: &str) -> Result<AssetId, AssetIdParseError> {
        let uuid = Uuid::parse_str(s)?;
        Ok(AssetId(uuid))
    }
}

// ---------------------------------------------------------------------------
// Resource trait
// ---------------------------------------------------------------------------

pub trait Resource: Send + Sync + 'static {}

// ---------------------------------------------------------------------------
// Asset trait
// ---------------------------------------------------------------------------

pub trait Asset: Resource {
    /// The catalog type name this asset is stored under.
    const TYPE_NAME: &'static str;
}

// ---------------------------------------------------------------------------
// AssetRef<T>
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
#[serde(transparent)]
pub struct AssetRef<T: Resource> {
    id: AssetId,
    #[serde(skip)]
    _marker: PhantomData<fn() -> T>,
}

impl<T: Resource> AssetRef<T> {
    pub const fn nil() -> Self {
        Self {
            id: AssetId::NIL,
            _marker: PhantomData,
        }
    }

    pub fn new(id: AssetId) -> Self {
        Self {
            id,
            _marker: PhantomData,
        }
    }

    pub fn from_uuid(uuid: Uuid) -> Self {
        Self::new(AssetId::from_uuid(uuid))
    }

    pub fn id(&self) -> AssetId {
        self.id
    }

    pub fn uuid(&self) -> Uuid {
        self.id.value()
    }

    pub fn is_nil(&self) -> bool {
        self.id == AssetId::NIL
    }

    pub fn to_bytes(&self) -> [u8; 16] {
        *self.id.value().as_bytes()
    }

    pub fn from_bytes(bytes: [u8; 16]) -> Self {
        Self::new(AssetId::from_uuid(Uuid::from_bytes(bytes)))
    }
}

impl<T: Resource> Default for AssetRef<T> {
    fn default() -> Self {
        Self::nil()
    }
}

impl<T: Resource> Clone for AssetRef<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: Resource> Copy for AssetRef<T> {}

impl<T: Resource> fmt::Debug for AssetRef<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AssetRef<{}>({})", core::any::type_name::<T>(), self.id)
    }
}

impl<T: Resource> PartialEq for AssetRef<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl<T: Resource> Eq for AssetRef<T> {}

impl<T: Resource> core::hash::Hash for AssetRef<T> {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

// ---------------------------------------------------------------------------
// AssetTypeId
// ---------------------------------------------------------------------------

static NEXT_ASSET_TYPE_ID: AtomicUsize = AtomicUsize::new(0);

#[cfg(feature = "std")]
static ASSET_TYPE_ID_MAP: OnceLock<Mutex<HashMap<TypeId, AssetTypeId>>> = OnceLock::new();

#[cfg(feature = "std")]
fn asset_type_id_map() -> &'static Mutex<HashMap<TypeId, AssetTypeId>> {
    ASSET_TYPE_ID_MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(not(feature = "std"))]
static ASSET_TYPE_ID_MAP: Once<Mutex<HashMap<TypeId, AssetTypeId>>> = Once::new();

#[cfg(not(feature = "std"))]
fn asset_type_id_map() -> &'static Mutex<HashMap<TypeId, AssetTypeId>> {
    ASSET_TYPE_ID_MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct AssetTypeId(pub usize);

impl AssetTypeId {
    #[cfg(feature = "std")]
    pub fn of<T: 'static>() -> AssetTypeId {
        let key = TypeId::of::<T>();
        let mut map = asset_type_id_map().lock().expect("asset type id map poisoned");
        *map.entry(key)
            .or_insert_with(|| AssetTypeId(NEXT_ASSET_TYPE_ID.fetch_add(1, Ordering::Relaxed)))
    }

    #[cfg(not(feature = "std"))]
    pub fn of<T: 'static>() -> AssetTypeId {
        let key = TypeId::of::<T>();
        let mut map = asset_type_id_map().lock();
        *map.entry(key)
            .or_insert_with(|| AssetTypeId(NEXT_ASSET_TYPE_ID.fetch_add(1, Ordering::Relaxed)))
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/asset_id/proptest_tests/mod.rs"]
mod proptest_tests;

#[cfg(test)]
#[path = "tests/asset_id/mod.rs"]
mod tests;
