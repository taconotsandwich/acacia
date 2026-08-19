use std::any::TypeId;
use std::collections::HashMap;
use std::fmt;
use std::marker::PhantomData;
use std::str::FromStr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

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
        AssetId(Uuid::new_v4())
    }

    pub fn from_uuid(uuid: Uuid) -> AssetId {
        AssetId(uuid)
    }

    pub fn uuid(&self) -> Uuid {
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
        self.id.uuid()
    }

    pub fn is_nil(&self) -> bool {
        self.id == AssetId::NIL
    }

    pub fn to_bytes(&self) -> [u8; 16] {
        *self.id.uuid().as_bytes()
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
        write!(f, "AssetRef<{}>({})", std::any::type_name::<T>(), self.id)
    }
}

impl<T: Resource> PartialEq for AssetRef<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl<T: Resource> Eq for AssetRef<T> {}

impl<T: Resource> std::hash::Hash for AssetRef<T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

// ---------------------------------------------------------------------------
// AssetTypeId
// ---------------------------------------------------------------------------

static NEXT_ASSET_TYPE_ID: AtomicUsize = AtomicUsize::new(0);
static ASSET_TYPE_ID_MAP: OnceLock<Mutex<HashMap<TypeId, AssetTypeId>>> = OnceLock::new();

fn asset_type_id_map() -> &'static Mutex<HashMap<TypeId, AssetTypeId>> {
    ASSET_TYPE_ID_MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct AssetTypeId(pub usize);

impl AssetTypeId {
    pub fn of<T: 'static>() -> AssetTypeId {
        let key = TypeId::of::<T>();
        let mut map = asset_type_id_map()
            .lock()
            .expect("asset type id map poisoned");
        *map.entry(key)
            .or_insert_with(|| AssetTypeId(NEXT_ASSET_TYPE_ID.fetch_add(1, Ordering::Relaxed)))
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod proptest_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn asset_id_serde_proptest(bytes in proptest::array::uniform16(0u8..=255u8)) {
            let uuid = uuid::Uuid::from_bytes(bytes);
            let original = AssetId::from_uuid(uuid);
            let displayed = original.to_string();
            let parsed: AssetId = displayed.parse().expect("Display->FromStr round-trip failed");
            prop_assert_eq!(original, parsed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_id_new_is_unique() {
        let a = AssetId::new();
        let b = AssetId::new();
        assert_ne!(a, b);
    }

    #[test]
    fn from_stable_name_matches_managed_derivation() {
        // Golden value computed from the managed `AssetId.FromStableName`
        // (SHA-256 of the UTF-8 name, first 16 bytes, version 5, RFC 4122
        // variant, big-endian Guid). Keeps Rust and C# byte-for-byte in sync
        // so staged project settings cache under the id `ProjectSettings.Get`
        // looks up.
        let id = AssetId::from_stable_name("settings://render_pipeline");
        assert_eq!(id.to_string(), "e074619e-c74a-5464-843c-2ca8cc3ffde2");
    }

    #[test]
    fn from_stable_name_is_deterministic_and_distinct() {
        let a = AssetId::from_stable_name("settings://render_pipeline");
        let b = AssetId::from_stable_name("settings://render_pipeline");
        let c = AssetId::from_stable_name("settings://physics");
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn asset_id_nil_is_distinct_from_new() {
        let id = AssetId::new();
        assert_ne!(AssetId::NIL, id);
    }

    #[test]
    fn asset_id_nil_sentinel() {
        assert_eq!(AssetId::NIL.uuid(), Uuid::nil());
    }

    #[test]
    fn asset_id_display_fromstr_round_trip() {
        let original = AssetId::new();
        let s = original.to_string();
        let parsed: AssetId = s.parse().expect("round-trip parse failed");
        assert_eq!(original, parsed);
    }

    #[test]
    fn asset_id_serde_toml_round_trip() {
        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        struct Wrapper {
            id: AssetId,
        }

        let original = Wrapper { id: AssetId::new() };
        let serialized = toml::to_string(&original).expect("serialization failed");
        let deserialized: Wrapper = toml::from_str(&serialized).expect("deserialization failed");
        assert_eq!(original, deserialized);
    }

    #[test]
    fn asset_id_from_uuid() {
        let uuid = Uuid::new_v4();
        let id = AssetId::from_uuid(uuid);
        assert_eq!(id.uuid(), uuid);
    }

    #[test]
    fn asset_id_subasset_is_deterministic() {
        let parent = AssetId::new();
        // Same inputs always derive the same id.
        assert_eq!(
            AssetId::subasset(parent, "lod/0"),
            AssetId::subasset(parent, "lod/0")
        );
    }

    #[test]
    fn asset_id_subasset_varies_by_fragment_and_parent() {
        let parent = AssetId::new();
        // Different fragments under the same parent are distinct.
        assert_ne!(
            AssetId::subasset(parent, "lod/0"),
            AssetId::subasset(parent, "lod/1")
        );
        // The same fragment under different parents is distinct.
        let other = AssetId::new();
        assert_ne!(
            AssetId::subasset(parent, "lod/0"),
            AssetId::subasset(other, "lod/0")
        );
        // And a derived subasset is never its parent.
        assert_ne!(AssetId::subasset(parent, "lod/0"), parent);
    }

    #[test]
    fn asset_id_fromstr_invalid() {
        let result = "not-a-valid-uuid".parse::<AssetId>();
        assert!(result.is_err());
    }

    #[test]
    fn asset_type_id_same_type_same_id() {
        struct Foo;
        let a = AssetTypeId::of::<Foo>();
        let b = AssetTypeId::of::<Foo>();
        assert_eq!(a, b);
    }

    #[test]
    fn asset_type_id_different_types_different_ids() {
        struct Bar;
        struct Baz;
        let a = AssetTypeId::of::<Bar>();
        let b = AssetTypeId::of::<Baz>();
        assert_ne!(a, b);
    }

    #[test]
    fn asset_id_copy_semantics() {
        let original = AssetId::new();
        let copy = original;
        assert_eq!(original, copy);
    }

    #[test]
    fn asset_id_debug_short_form() {
        let id = AssetId::new();
        let debug = format!("{:?}", id);
        let display = format!("{}", id);
        assert!(debug.len() < display.len());
        let inner_hex = id.uuid().simple().to_string();
        assert!(debug.contains(&inner_hex[..8]));
    }

    #[test]
    fn asset_id_nil_display_fromstr_round_trip() {
        let s = AssetId::NIL.to_string();
        let parsed: AssetId = s.parse().expect("nil round-trip parse failed");
        assert_eq!(AssetId::NIL, parsed);
    }

    #[test]
    fn asset_type_id_ordering() {
        struct Alpha;
        struct Beta;
        let a = AssetTypeId::of::<Alpha>();
        let b = AssetTypeId::of::<Beta>();
        assert!(a != b);
        assert!(a < b || b < a);
    }

    #[test]
    fn asset_ref_nil_is_nil() {
        struct Dummy;
        impl Resource for Dummy {}
        impl Asset for Dummy {
            const TYPE_NAME: &'static str = "Dummy";
        }

        let r = AssetRef::<Dummy>::nil();
        assert!(r.is_nil());
        assert_eq!(r.id(), AssetId::NIL);
    }

    #[test]
    fn asset_ref_from_uuid_round_trip() {
        struct Dummy;
        impl Resource for Dummy {}
        impl Asset for Dummy {
            const TYPE_NAME: &'static str = "Dummy";
        }

        let uuid = Uuid::new_v4();
        let r = AssetRef::<Dummy>::from_uuid(uuid);
        assert_eq!(r.uuid(), uuid);
        assert!(!r.is_nil());
    }

    #[test]
    fn asset_ref_to_from_bytes() {
        struct Dummy;
        impl Resource for Dummy {}
        impl Asset for Dummy {
            const TYPE_NAME: &'static str = "Dummy";
        }

        let original = AssetRef::<Dummy>::new(AssetId::new());
        let bytes = original.to_bytes();
        let recovered = AssetRef::<Dummy>::from_bytes(bytes);
        assert_eq!(original, recovered);
    }

    #[test]
    fn asset_ref_copy_clone() {
        struct Dummy;
        impl Resource for Dummy {}
        impl Asset for Dummy {
            const TYPE_NAME: &'static str = "Dummy";
        }

        let a = AssetRef::<Dummy>::new(AssetId::new());
        let b = a;
        assert_eq!(a, b);
    }

    #[test]
    fn asset_ref_default_is_nil() {
        struct Dummy;
        impl Resource for Dummy {}
        impl Asset for Dummy {
            const TYPE_NAME: &'static str = "Dummy";
        }

        let r = AssetRef::<Dummy>::default();
        assert!(r.is_nil());
    }

    #[test]
    fn asset_id_default_is_random() {
        // Default delegates to AssetId::new(), so two defaults are distinct.
        assert_ne!(AssetId::default(), AssetId::default());
    }

    #[test]
    fn asset_id_is_send_sync() {
        // Compile-time guarantee, enforced as a test (was a `const _` block).
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<AssetId>();
    }

    #[test]
    #[allow(clippy::clone_on_copy)]
    fn asset_ref_clone_debug_hash() {
        struct Dummy;
        impl Resource for Dummy {}

        let r = AssetRef::<Dummy>::new(AssetId::new());

        let cloned = r.clone();
        assert_eq!(r, cloned);

        let dbg = format!("{:?}", r);
        assert!(dbg.contains("AssetRef"));

        let mut set = std::collections::HashSet::new();
        set.insert(r);
        assert!(set.contains(&cloned));
    }
}
